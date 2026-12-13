import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { backupApi, type BackupEntry, type BackupFolder, type BackupPurpose, type BackupReport, type BackupSettings } from './backupApi'
import { Icon } from './Icons'
import { explain, type Project } from './native'
import './backup-dialog.css'

type Props = { project: Project; onClose: () => void; closeNotice?: string }
const verification = { verified: '校验通过', failed: '校验失败', unchecked: '尚未校验' }
const date = (seconds: number) => new Date(seconds * 1000).toLocaleString('zh-CN', { hour12: false })
const size = (bytes: number) => {
  if (bytes < 1024) return bytes + ' B'
  if (bytes < 1024 ** 2) return (bytes / 1024).toFixed(1) + ' KiB'
  return (bytes / 1024 ** 2).toLocaleString('zh-CN', { maximumFractionDigits: 1 }) + ' MiB'
}

export function BackupDialog(props: Props) {
  return <ProjectBackups key={props.project.id} {...props} />
}

function ProjectBackups({ project, onClose, closeNotice }: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const heading = useRef<HTMLHeadingElement>(null)
  const safeChoice = useRef<HTMLButtonElement>(null)
  const titleId = useId()
  const active = useRef(false)
  const occupied = useRef(false)
  const task = useRef<string | null>(null)
  const held = useRef(new Set<string>())
  const [entries, setEntries] = useState<BackupEntry[]>([])
  const [settings, setSettings] = useState<BackupSettings | null>(null)
  const [enabled, setEnabled] = useState(false)
  const [minutes, setMinutes] = useState('30')
  const [selectedFolder, setSelectedFolder] = useState<BackupFolder | null>(null)
  const [restore, setRestore] = useState<{ entry: BackupEntry; folder: BackupFolder } | null>(null)
  const [busy, setBusy] = useState('读取备份清单')
  const [job, setJob] = useState<string | null>(null)
  const [cancelRequested, setCancelRequested] = useState(false)
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')
  const [automaticError, setAutomaticError] = useState<string | null>(null)
  const locked = Boolean(busy)
  const interval = Number(minutes)
  const validMinutes = Number.isInteger(interval) && interval >= 5 && interval <= 1440
  const folderName = selectedFolder?.path ?? settings?.folder

  function release(token: string) {
    if (held.current.delete(token)) void backupApi.release(token).catch(() => {})
  }
  function applySettings(value: BackupSettings) {
    setSettings(value)
    setEnabled(value.enabled)
    setMinutes(String(value.intervalMinutes))
  }

  useLayoutEffect(() => {
    const el = dialog.current!
    active.current = true
    el.showModal()
    heading.current?.focus()
    return () => {
      active.current = false
      el.close()
      if (task.current) void backupApi.cancel(task.current).catch(() => {})
      for (const token of held.current) release(token)
    }
  }, [])
  useEffect(() => {
    let stale = false
    void backupApi.state(project.id).then(state => {
      if (!stale) { setEntries(state.entries); applySettings(state.settings); setAutomaticError(state.lastError ?? null) }
    }).catch(cause => { if (!stale) setError(explain(cause)) })
      .finally(() => { if (!stale) setBusy('') })
    return () => { stale = true }
  }, [project.id])
  useEffect(() => { if (restore) safeChoice.current?.focus() }, [restore])

  async function run(label: string, operation: () => Promise<void>) {
    if (occupied.current || locked) return
    occupied.current = true
    setBusy(label); setError(''); setNotice('')
    try { await operation() }
    catch (cause) { if (active.current) setError(explain(cause)) }
    finally {
      occupied.current = false
      if (active.current) setBusy('')
    }
  }
  async function choose(purpose: BackupPurpose) {
    const folder = await backupApi.choose(project.id, purpose)
    if (folder) {
      held.current.add(folder.token)
      if (!active.current) { release(folder.token); return null }
    }
    return folder
  }
  async function refresh() {
    const state = await backupApi.state(project.id)
    if (active.current) {
      setEntries(state.entries)
      setAutomaticError(state.lastError ?? null)
      if (!settings) applySettings(state.settings)
    }
  }
  async function perform(label: string, operation: (id: string) => Promise<BackupReport>, result: string) {
    const id = crypto.randomUUID()
    task.current = id
    setJob(id); setCancelRequested(false); setBusy(label)
    try {
      const report = await operation(id)
      if (active.current) setNotice(result + ' · ' + report.path)
    } finally {
      task.current = null
      if (active.current) {
        setJob(null)
        try { await refresh() } catch (cause) { setError(explain(cause)) }
      }
    }
  }
  async function pickedJob(kind: 'backup' | 'verify') {
    await run('选择目录', async () => {
      const folder = await choose(kind)
      if (!folder) return
      try {
        if (kind === 'backup') await perform('正在创建备份', id => backupApi.create(project.id, folder.token, id), '备份完成')
        else await perform('正在校验备份', id => backupApi.import(project.id, folder.token, id), '校验通过，已加入清单')
      } finally { release(folder.token) }
    })
  }
  function askRestore(entry: BackupEntry) {
    void run('选择还原目录', async () => {
      const folder = await choose('restore')
      if (folder) setRestore({ entry, folder })
    })
  }
  function dismissRestore() {
    if (!restore || occupied.current || locked) return
    release(restore.folder.token); setRestore(null)
  }
  function confirmRestore() {
    if (!restore) return
    const { entry, folder } = restore
    void run('正在还原', async () => {
      setRestore(null)
      try { await perform('正在还原完整副本', id => backupApi.restore(project.id, entry.id, folder.token, id), '独立副本还原完成') }
      finally { release(folder.token) }
    })
  }
  async function cancel(id: string) {
    setCancelRequested(true)
    try {
      const accepted = await backupApi.cancel(id)
      if (active.current && task.current === id) {
        setNotice(accepted ? '已请求取消，正在等待任务结束。' : '任务即将结束，正在等待最终结果。')
      }
    } catch (cause) {
      if (active.current && task.current === id) { setCancelRequested(false); setError(explain(cause)) }
    }
  }
  function close() {
    if (locked || occupied.current) return
    if (restore) dismissRestore()
    else onClose()
  }

  return <dialog className="modal backup-dialog" ref={dialog} aria-labelledby={titleId}
    onCancel={event => { event.preventDefault(); close() }}
    onKeyDown={event => {
      event.stopPropagation()
      if (event.nativeEvent.isComposing && event.key === 'Escape') event.preventDefault()
      if (event.key === 'F5' || (event.ctrlKey && ['KeyW', 'KeyR', 'KeyP'].includes(event.code))) event.preventDefault()
    }}>
    <div className="modal-title"><h2 id={titleId} ref={heading} tabIndex={-1}>项目备份与恢复</h2>
      <button className="tool" aria-label="关闭" disabled={locked} onClick={close}><Icon name="close" /></button>
    </div>
    <div className="backup-body">
      <p className="backup-project">{project.title}</p>
      {restore ? <section className="backup-confirm">
        <h3>确认还原到独立位置？</h3>
        <dl><dt>备份</dt><dd>{restore.entry.path}</dd><dt>目标目录</dt><dd>{restore.folder.path}</dd></dl>
        <p>还原会在目标目录内新建完整副本，保留现有项目与文件。副本沿用本机身份绑定，还原后不会自动登记为可在其他设备或账户打开的项目。</p>
        <div className="actions"><button ref={safeChoice} onClick={dismissRestore}>返回清单</button>
          <button className="primary" onClick={confirmRestore}>确认还原完整副本</button></div>
      </section> : <>
        <section aria-label="备份清单">
          <div className="backup-heading"><h3>备份清单</h3><div className="actions">
            <button disabled={locked} onClick={() => void run('读取备份清单', refresh)}>刷新</button>
            <button disabled={locked} onClick={() => void run('读取备份清单', refresh)}>刷新备份清单</button>
            <button disabled={locked} onClick={() => void pickedJob('verify')}>校验已有备份目录</button>
            <button className="primary" disabled={locked} onClick={() => void pickedJob('backup')}>立即备份</button>
          </div></div>
          {settings && !entries.length && <p className="backup-empty">此项目暂无备份记录。</p>}
          <ul className="backup-entries">{entries.map(entry => <li key={entry.id}>
            <div className="backup-heading"><strong>{date(entry.createdAt)}</strong>
              <span className={'backup-verification ' + entry.verification}>{verification[entry.verification]}</span></div>
            <p className="backup-path">{entry.path}</p>
            <div className="backup-heading"><small title={entry.bytes.toLocaleString() + ' 字节'}>{size(entry.bytes)} · {entry.files.toLocaleString()} 个文件</small>
              <div className="actions"><button disabled={locked} onClick={() => void run('正在校验备份', () =>
                perform('正在校验备份', id => backupApi.verify(project.id, entry.id, id), '校验通过'))}>校验</button>
                <button disabled={locked || entry.verification !== 'verified'} onClick={() => askRestore(entry)}>还原到独立位置</button></div></div>
          </li>)}</ul>
        </section>
        {settings && <section className="backup-auto" aria-label="自动备份设置">
          <h3>自动备份</h3>
          <p className="form-hint">应用运行且此项目打开期间，按设定间隔创建备份。</p>
          {automaticError && <p className="form-error">最近自动备份失败 · {automaticError}</p>}
          <label><input type="checkbox" checked={enabled} disabled={locked} onChange={e => setEnabled(e.target.checked)} />启用自动备份</label>
          <div className="backup-folder"><button disabled={locked} onClick={() => void run('选择自动备份目录', async () => {
            const folder = await choose('backup')
            if (folder) { if (selectedFolder) release(selectedFolder.token); setSelectedFolder(folder) }
          })}>选择备份目录</button><span>{folderName || '尚未设置目录'}</span></div>
          <div className="backup-heading"><label>间隔（分钟）
            <input type="number" min={5} max={1440} step={1} value={minutes} disabled={locked} aria-invalid={!validMinutes}
              onChange={e => setMinutes(e.target.value)} /></label>
            <button disabled={locked || !validMinutes || (enabled && !folderName)} onClick={() => void run('保存自动备份设置', async () => {
              const saved = await backupApi.configure(project.id, selectedFolder?.token ?? null, enabled, interval)
              if (active.current) {
                if (selectedFolder) release(selectedFolder.token)
                setSelectedFolder(null); applySettings(saved); setNotice('自动备份设置已保存。')
              }
            })}>保存设置</button></div>
          {!validMinutes && <p className="form-error">请输入 5 至 1440 之间的整数。</p>}
        </section>}
      </>}
    </div>
    <div className="backup-status">
      {closeNotice && <p className="form-hint">{closeNotice}</p>}<p role="status">{busy || notice}</p>{error && <p role="alert" className="form-error">{error}</p>}
      {job && <button disabled={cancelRequested} onClick={() => void cancel(job)}>{cancelRequested ? '等待取消结果' : '取消任务'}</button>}
    </div>
  </dialog>
}
