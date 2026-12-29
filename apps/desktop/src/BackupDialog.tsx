import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { BackupBrowser } from './BackupBrowser'
import { backupApi, type BackupEntry, type BackupFolder, type BackupPurpose, type BackupReport, type BackupSettings, type BackupView } from './backupApi'
import { allBackups, checkDestination, checkedCatalog, checkReceipt, checkSettings, currentBackup, filterBackups,
  localTime, schemaLabel, sizeLabel, validFolder, validId } from './backupCatalog'
import { Icon } from './Icons'
import { explain, type Project } from './native'
import './backup-dialog.css'

type Props = { project: Project; onClose: () => void; closeNotice?: string }
type Job = { id: string; cancelRequested: boolean; stopAfterCheck: boolean }
type Check = { kind: 'backup' | 'import'; folder: string } | { kind: 'verify'; source: BackupEntry }

export function BackupDialog(props: Props) {
  return <ProjectBackups key={props.project.id} {...props} />
}

function ProjectBackups({ project, onClose, closeNotice }: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const heading = useRef<HTMLHeadingElement>(null)
  const safeChoice = useRef<HTMLButtonElement>(null)
  const returnFocus = useRef<string | null>(null)
  const titleId = useId()
  const active = useRef(false)
  const occupied = useRef(false)
  const task = useRef<Job | null>(null)
  const held = useRef(new Set<string>())
  const [view, setView] = useState<BackupView | null>(null)
  const [ready, setReady] = useState(false)
  const [filters, setFilters] = useState(allBackups)
  const [selection, setSelection] = useState<string>()
  const [uncertain, setUncertain] = useState(new Set<string>())
  const [automatic, setAutomatic] = useState(false)
  const [enabled, setEnabled] = useState(false)
  const [minutes, setMinutes] = useState('30')
  const [selectedFolder, setSelectedFolder] = useState<BackupFolder | null>(null)
  const [restore, setRestore] = useState<{ entry: BackupEntry; folder: BackupFolder } | null>(null)
  const [busy, setBusy] = useState('读取备份清单')
  const [job, setJob] = useState<Job | null>(null)
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')
  const [lastCopy, setLastCopy] = useState('')
  const locked = Boolean(busy)
  const interval = Number(minutes)
  const validMinutes = Number.isInteger(interval) && interval >= 5 && interval <= 1440
  const settings = view?.settings
  const folderName = selectedFolder?.path ?? settings?.folder
  const dirty = selectedFolder || enabled !== settings?.enabled || minutes !== String(settings?.intervalMinutes)
  // A failed or interrupted verification can leave a previous status on disk.
  // Keep the row read-only for restore until a fresh receipt matches the catalog.
  const entries = useMemo(() => (view?.entries ?? []).map(row =>
    uncertain.has(row.id) && row.verification === 'verified' ? { ...row, verification: 'unchecked' as const } : row
  ), [view, uncertain])

  function release(token: string) {
    if (held.current.delete(token)) void backupApi.release(token).catch(() => {})
  }
  function applySettings(value: BackupSettings) {
    if (selectedFolder) release(selectedFolder.token)
    setSelectedFolder(null)
    setEnabled(value.enabled)
    setMinutes(String(value.intervalMinutes))
  }
  function applyView(value: BackupView) {
    if (!settings || !dirty) applySettings(value.settings)
    setSelection(selection ?? filterBackups(entries, filters)[0]?.id)
    setView(value)
    setReady(true)
  }
  useLayoutEffect(() => {
    const el = dialog.current!
    active.current = true
    el.showModal()
    heading.current?.focus()
    return () => {
      active.current = false
      el.close()
      if (task.current && !task.current.cancelRequested) void backupApi.cancel(task.current.id).catch(() => {})
      for (const token of held.current) release(token)
    }
  }, [])
  useEffect(() => {
    let stale = false
    void backupApi.state(project.id).then(state => {
      if (!stale) applyView(checkedCatalog(state, project.id))
    }).catch(cause => { if (!stale) setError(explain(cause)) })
      .finally(() => { if (!stale) setBusy('') })
    return () => { stale = true }
  }, [project.id])
  useLayoutEffect(() => {
    if (locked) return
    if (error) dialog.current?.querySelector<HTMLElement>('[role=alert]')?.focus()
    else if (restore || automatic) safeChoice.current?.focus()
    else if (returnFocus.current) {
      dialog.current?.querySelector<HTMLElement>(returnFocus.current)?.focus()
      returnFocus.current = null
    }
    else if (!dialog.current?.contains(document.activeElement)) heading.current?.focus()
  }, [restore, automatic, locked, error])

  async function run(label: string, operation: () => Promise<void>) {
    if (!active.current || occupied.current || locked) return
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
    if (!folder) { if (active.current) setNotice('已取消选择目录。'); return null }
    if (!validId(folder.token) || held.current.has(folder.token)) throw new Error('目录授权无效，请重新选择。')
    held.current.add(folder.token)
    if (!active.current) { release(folder.token); return null }
    if (!validFolder(folder.path)) {
      release(folder.token)
      throw new Error('所选目录无效，请选择本机文件夹。')
    }
    return folder
  }
  async function refresh() {
    try {
      const state = checkedCatalog(await backupApi.state(project.id), project.id)
      if (active.current) applyView(state)
      return state.entries
    } catch (cause) {
      if (active.current) setReady(false)
      throw new Error('无法确认最新清单，请刷新后重试。' + explain(cause))
    }
  }
  async function perform(label: string, operation: (id: string) => Promise<BackupReport>) {
    const current = { id: crypto.randomUUID(), cancelRequested: false, stopAfterCheck: false }
    task.current = current
    setJob({ ...current }); setBusy(label)
    try {
      const report = await operation(current.id)
      return { report, cancelled: current.stopAfterCheck }
    } finally {
      task.current = null
      if (active.current) { setJob(null); setBusy('核对操作结果') }
    }
  }
  async function cancel() {
    const current = task.current
    if (!current || current.cancelRequested) return
    current.cancelRequested = true
    current.stopAfterCheck = true
    setJob({ ...current }); setBusy('正在请求取消，等待任务结束。')
    try {
      const accepted = await backupApi.cancel(current.id)
      if (active.current && task.current === current)
        setBusy(accepted ? '已请求取消，正在等待任务结束。' : '任务即将结束，正在等待最终结果。')
    } catch (cause) {
      if (active.current && task.current === current) {
        current.cancelRequested = false
        setJob({ ...current }); setBusy('取消请求失败，仍在等待结果。' + explain(cause))
      }
    }
  }

  async function checkedJob(label: string, operation: (id: string) => Promise<BackupReport>, expected: Check) {
    const outcome = await perform(label, operation).catch(cause => ({ failure: explain(cause) }))
    if (!active.current) return
    // Also reload on cancellation and failure. The native verifier may have
    // persisted a failed/unchecked status, or refused to update the catalog.
    try {
      const latest = await refresh().catch(cause => {
        const detail = 'failure' in outcome ? outcome.failure : '任务已返回，结果待确认。'
        throw new Error(detail + ' ' + explain(cause))
      })
      if ('failure' in outcome) throw new Error(outcome.failure)
      const report = checkReceipt(outcome.report, project.id, expected)
      const entry = currentBackup(latest, report)
      setUncertain(previous => {
        const next = new Set(previous)
        next.delete(entry.id)
        return next
      })
      if (!filterBackups([entry], filters).length) setFilters(allBackups)
      setSelection(entry.id)
      return { entry, cancelled: outcome.cancelled, latest }
    } catch (cause) {
      const source = expected.kind === 'verify' ? expected.source :
        expected.kind === 'import' ? entries.find(row => row.path === expected.folder) : undefined
      if (source) setUncertain(previous => new Set(previous).add(source.id))
      if (expected.kind === 'verify') throw new Error(explain(cause) + ' 备份 · ' + expected.source.path)
      throw cause
    }
  }
  function pickedJob(kind: 'backup' | 'import') {
    void run('选择目录', async () => {
      const folder = await choose(kind === 'backup' ? 'backup' : 'verify')
      if (!folder) return
      try {
        const create = kind === 'backup'
        if (create) checkDestination(folder.path, project.path, entries)
        const result = await checkedJob(create ? '正在创建备份' : '正在校验备份',
          id => (create ? backupApi.create : backupApi.import)(project.id, folder.token, id),
          { kind, folder: folder.path })
        if (result) setNotice((create ? '备份完成' : '校验通过，已加入清单') + ' · ' + result.entry.path)
      } catch (cause) { throw new Error(explain(cause) + ' 所选目录 · ' + folder.path) }
      finally { release(folder.token) }
    })
  }
  function verify(entry: BackupEntry) {
    return checkedJob('正在校验备份', id => backupApi.verify(project.id, entry.id, id), { kind: 'verify', source: entry })
  }
  function askRestore(entry: BackupEntry) {
    if (!ready || !entry.manifestSha256 || entry.verification !== 'verified') return
    void run('选择还原目录', async () => {
      const folder = await choose('restore')
      if (!folder) return
      let keep = false
      try {
        checkDestination(folder.path, project.path, entries)
        const result = await verify(entry)
        if (!active.current || !result) return
        if (result.cancelled) { setNotice('已停止还原流程，未创建副本。'); return }
        checkDestination(folder.path, project.path, result.latest)
        setRestore({ entry: result.entry, folder })
        keep = true
      } catch (cause) { throw new Error(explain(cause) + ' 未开始还原。目标目录 · ' + folder.path) }
      finally { if (!keep) release(folder.token) }
    })
  }
  function dismissRestore() {
    if (!restore || occupied.current || locked) return
    release(restore.folder.token)
    returnFocus.current = '.backup-row[aria-selected=true]'
    setRestore(null)
    setNotice('已取消还原，未创建副本。')
  }
  function confirmRestore() {
    if (!restore) return
    const { entry, folder } = restore
    void run('核对备份与目标目录', async () => {
      setRestore(null)
      try {
        const latest = await refresh()
        if (!active.current) return
        currentBackup(latest, entry)
        checkDestination(folder.path, project.path, latest)
        const { report } = await perform('正在还原完整副本', id => backupApi.restore(project.id, entry.id, folder.token, id))
        checkReceipt(report, project.id, { kind: 'restore', source: entry, folder: folder.path })
        setNotice('独立副本还原完成 · ' + report.path)
        setLastCopy(report.path)
      } catch (cause) { throw new Error(explain(cause) + ' 请核对目标目录 · ' + folder.path) }
      finally { release(folder.token) }
    })
  }
  function saveSettings() {
    void run('保存自动备份设置', async () => {
      try {
        if (selectedFolder) checkDestination(selectedFolder.path, project.path, entries)
        const saved = checkSettings(await backupApi.configure(project.id, selectedFolder?.token ?? null, enabled, interval))
        if (saved.enabled !== enabled || saved.intervalMinutes !== interval || saved.folder !== folderName)
          throw new Error('无法确认自动备份设置，请刷新后重试。')
        if (!active.current) return
        applySettings(saved)
        setView(previous => previous && { ...previous, settings: saved, lastError: null })
        setNotice('自动备份设置已保存。')
      } catch (cause) {
        if (!selectedFolder) throw cause
        release(selectedFolder.token)
        setSelectedFolder({ ...selectedFolder, token: '' })
        throw new Error(explain(cause) + ' 请重新选择备份目录。')
      }
    })
  }
  function close() {
    if (locked || occupied.current) return
    if (restore) dismissRestore()
    else if (automatic) { returnFocus.current = '.backup-settings'; setAutomatic(false); setError('') }
    else onClose()
  }

  return <dialog className="modal backup-dialog" ref={dialog} aria-labelledby={titleId}
    onCancel={event => { event.preventDefault(); close() }}
    onKeyDown={event => {
      event.stopPropagation()
      if (event.nativeEvent.isComposing || event.keyCode === 229) {
        if (event.key === 'Escape' || event.key === 'Enter' && event.target instanceof HTMLButtonElement) event.preventDefault()
        return
      }
      if (event.ctrlKey && event.code === 'KeyF') {
        event.preventDefault()
        dialog.current?.querySelector<HTMLInputElement>('input[type=search]')?.select()
      }
      if (event.key === 'F5' || (event.ctrlKey && ['KeyW', 'KeyR', 'KeyP'].includes(event.code))) event.preventDefault()
    }}>
    <div className="modal-title">
      <h2 id={titleId} ref={heading} tabIndex={-1}>项目备份与恢复</h2>
      <span className="backup-project" title={project.title}>{project.title}</span>
      {!restore && !automatic && settings && <button className="backup-settings" disabled={locked}
        onClick={() => { setAutomatic(true); setError(''); setNotice('') }}>自动备份{dirty ? ' · 未保存' : settings.enabled ? ' · 已启用' : ''}</button>}
      <button className="tool" aria-label={restore || automatic ? '返回' : '关闭'} disabled={locked} onClick={close}><Icon name="close" /></button>
    </div>
    <div className="backup-body">
      {restore ? <section className="backup-confirm">
        <div tabIndex={0}>
          <h3>确认还原到独立位置？</h3>
          <p>已重新校验 · {localTime(restore.entry.createdAt)} · 版本 {schemaLabel(restore.entry.schema)} · {sizeLabel(restore.entry.bytes)}</p>
          <dl><dt>备份</dt><dd dir="ltr" tabIndex={0}>{restore.entry.path}</dd>
            <dt>目标目录</dt><dd dir="ltr" tabIndex={0}>{restore.folder.path}</dd></dl>
          <p>将在目标目录内新建完整副本，保留现有项目与文件。副本沿用本机身份绑定，不会自动打开或登记成新项目。</p>
        </div>
        <div className="actions"><button ref={safeChoice} onClick={dismissRestore}>返回清单</button>
          <button className="primary" onClick={confirmRestore}>确认还原完整副本</button></div>
      </section> : automatic && settings ? <section className="backup-auto" aria-label="自动备份设置">
        <div>
          <h3>自动备份</h3>
          <p className="form-hint">应用运行且此项目打开期间，按设定间隔创建备份。</p>
          <label><input type="checkbox" checked={enabled} disabled={locked} onChange={e => setEnabled(e.target.checked)} />启用自动备份</label>
          <div className="backup-folder"><button disabled={locked} onClick={() => void run('选择自动备份目录', async () => {
            const folder = await choose('backup')
            if (folder) { if (selectedFolder) release(selectedFolder.token); setSelectedFolder(folder) }
          })}>选择备份目录</button><span dir="ltr">{folderName || '尚未设置目录'}</span></div>
          <label>间隔（分钟）
            <input type="number" min={5} max={1440} step={1} value={minutes} disabled={locked} aria-invalid={!validMinutes}
              onChange={e => setMinutes(e.target.value)} /></label>
          {!validMinutes && <p className="form-error">请输入 5 至 1440 之间的整数。</p>}
          {selectedFolder?.token === '' && <p className="form-error">请重新选择备份目录。</p>}
        </div>
        <div className="actions">
          <button ref={safeChoice} disabled={locked} onClick={close}>返回清单</button>
          {dirty && <button disabled={locked} onClick={() => { applySettings(settings); setError(''); setNotice('') }}>放弃更改</button>}
          <button className="primary" disabled={locked || !ready || !validMinutes || (enabled && !folderName) || selectedFolder?.token === ''}
            onClick={saveSettings}>保存设置</button>
        </div>
      </section> : <BackupBrowser entries={entries} loaded={!!view} ready={ready} locked={locked}
        filters={filters} onFilters={setFilters} selection={selection}
        onSelect={id => { setSelection(id); setNotice(''); setError('') }}
        onRefresh={() => void run('读取备份清单', async () => { await refresh(); setNotice('备份清单已刷新。') })}
        onCreate={() => pickedJob('backup')} onImport={() => pickedJob('import')}
        onVerify={entry => void run('正在校验备份', async () => {
          const result = await verify(entry)
          if (result) setNotice('校验通过 · ' + result.entry.path)
        })} onRestore={askRestore} />}
    </div>
    <div className="backup-status">
      <div>
        {closeNotice && <p className="form-hint">{closeNotice}</p>}
        <p role="status">{busy || notice}</p>
        {error && <p role="alert" tabIndex={-1} className="form-error">{error}</p>}
        {!busy && !error && view?.lastError && <p className="form-error">最近备份任务 · {view.lastError}</p>}
        {lastCopy && !notice.endsWith(lastCopy) && <p className="backup-last-copy">上次还原的独立副本 · {lastCopy}</p>}
      </div>
      {job && <button disabled={job.cancelRequested} onClick={() => void cancel()}>{job.cancelRequested ? '等待取消结果' : '取消任务'}</button>}
    </div>
  </dialog>
}
