import { useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { DeferredComparison } from './DeferredComparison'
import { Icon } from './Icons'
import { affectedDrafts, draftDirectory, UnconfirmedDraft, type DraftEntry, type RecoveryAction } from './draftRecovery'
import { explain, type Project } from './native'
import './recovery-dialog.css'

type Confirmation = 'recover' | 'disk'
interface RecoveryDialogProps {
  project: Project
  busy: boolean
  error: string
  onResolve: (key: string, action: RecoveryAction) => Promise<string>
  onLater: () => void
}

function chapterName(entry: DraftEntry) {
  const position = entry.chapter.archived ? '已归档' : '第 ' + entry.chapterNumber + ' 章'
  return position + ' · ' + entry.chapter.title
}

export function RecoveryDialog({project, busy, error, onResolve, onLater}: RecoveryDialogProps) {
  const dialog = useRef<HTMLDialogElement>(null)
  const title = useRef<HTMLHeadingElement>(null)
  const cancel = useRef<HTMLButtonElement>(null)
  const recoverButton = useRef<HTMLButtonElement>(null)
  const diskButton = useRef<HTMLButtonElement>(null)
  const backupButton = useRef<HTMLButtonElement>(null)
  const copyButton = useRef<HTMLButtonElement>(null)
  const retry = useRef<HTMLButtonElement>(null)
  const directory = useRef<HTMLElement>(null)
  const inFlight = useRef(false)
  const returnToBackup = useRef(false)
  const [submitting, setSubmitting] = useState(false)
  const [selected, select] = useState('')
  const [notice, report] = useState('')
  const [decision, setDecision] = useState<{
    key: string; confirmation?: Confirmation; retry?: RecoveryAction; error?: string
  }>()
  const headingId = useId()
  const promptId = useId()
  const entries = useMemo(() => draftDirectory(project) ?? [], [project])
  const [initial] = useState(() => new Map(entries.map(({draft}, index) => [draft.id, index + 1])))
  const multiple = initial.size > 1
  const entry = entries.find(row => row.key === selected) ?? entries[0]
  const current = decision?.key === entry?.key ? decision : undefined
  const confirmation = current?.confirmation
  const unresolved = current?.retry
  const locked = busy || submitting
  const choosing = !locked && !confirmation && !unresolved
  const affected = entry && confirmation === 'recover' ? affectedDrafts(entries, entry) : 0

  useLayoutEffect(() => {
    const element = dialog.current!
    element.showModal()
    title.current?.focus()
    return () => element.close()
  }, [])

  useLayoutEffect(() => {
    const menu = directory.current
    if (!menu) return
    const reveal = () => menu.querySelector('[aria-pressed=true]')?.scrollIntoView({block: 'nearest', inline: 'nearest'})
    reveal()
    const observer = new ResizeObserver(reveal)
    observer.observe(menu)
    return () => observer.disconnect()
  }, [entry?.key])

  useLayoutEffect(() => {
    if (!locked) {
      if (unresolved) retry.current?.focus()
      else if (confirmation) cancel.current?.focus()
      else if (returnToBackup.current) backupButton.current?.focus()
      else if (current?.error) copyButton.current?.focus()
      returnToBackup.current = false
    }
  }, [confirmation, unresolved, locked, current?.error])

  function choose(row: DraftEntry) {
    if (!choosing || inFlight.current) return
    setDecision(undefined)
    report('')
    select(row.key)
  }

  function ask(action: Confirmation) {
    if (!choosing || inFlight.current) return
    report('')
    setDecision({key: entry.key, confirmation: action})
  }

  function later() {
    if (!locked && !inFlight.current) onLater()
  }

  async function resolve(action: RecoveryAction) {
    if (!entry || locked || inFlight.current || (action === 'recover' && !entry.canRecover)) return
    if (unresolved && unresolved !== action) return
    if (!unresolved && (action === 'recover' || action === 'disk') && action !== confirmation) return
    inFlight.current = true
    setSubmitting(true)
    report('')
    try {
      const message = await onResolve(entry.key, action)
      setDecision(undefined)
      report('《' + entry.work.title + '》' + chapterName(entry) + '　' + message)
      if (action !== 'backup') {
        select('')
        title.current?.focus()
      }
    } catch (cause) {
      setDecision({key: entry.key, confirmation, error: explain(cause),
        retry: cause instanceof UnconfirmedDraft ? action : undefined})
    } finally {
      returnToBackup.current = action === 'backup'
      inFlight.current = false
      setSubmitting(false)
    }
  }

  return <dialog ref={dialog} className="modal recovery-dialog" data-testid="recovery-dialog"
    aria-labelledby={headingId} aria-busy={locked} data-multiple={multiple}
    onKeyDown={event => {
      event.stopPropagation()
      if (event.key === 'F5' || (event.ctrlKey && ['KeyW', 'KeyR', 'KeyP'].includes(event.code))) event.preventDefault()
    }}
    onCancel={event => { event.preventDefault(); later() }}>
    <div className="modal-title">
      <h2 id={headingId} ref={title} tabIndex={-1}>发现上次未保存的草稿</h2>
      {multiple && <span className="recovery-progress" role="status" data-testid="recovery-progress">
        已处理 {initial.size - entries.length} / {initial.size} 份
      </span>}
      <button className="tool" aria-label="稍后处理，返回项目库" title="稍后处理，返回项目库"
        disabled={locked} onClick={later}><Icon name="close" /></button>
    </div>
    {!entry ? <div className="recovery-body">
      <p role="alert">未能核对草稿与原章节。请保留项目目录，返回项目库后重新打开。</p>
      <div className="actions"><button disabled={locked} onClick={later}>稍后处理</button></div>
    </div> : <>
      <div className="recovery-layout">
        {multiple && <nav ref={directory} aria-label="待处理草稿" className="recovery-directory"
          onKeyDown={event => {
            if (!choosing || event.nativeEvent.isComposing) return
            const index = entries.indexOf(entry)
            const position = event.key === 'Home' ? 0 : event.key === 'End' ? entries.length - 1 :
              event.key === 'ArrowUp' || event.key === 'ArrowLeft' ? Math.max(index - 1, 0) :
              event.key === 'ArrowDown' || event.key === 'ArrowRight' ? Math.min(index + 1, entries.length - 1) : undefined
            if (position === undefined) return
            event.preventDefault()
            choose(entries[position])
            directory.current?.querySelectorAll('button')[position]?.focus()
          }}>
          <h3>待处理 {entries.length} 份</h3>
          {entries.map(row => <button key={row.key} disabled={!choosing}
            data-testid="recovery-entry" data-draft-id={row.draft.id}
            aria-pressed={row === entry} tabIndex={row === entry ? 0 : -1}
            onClick={() => choose(row)}>
            <span>草稿 {initial.get(row.draft.id)}<span className={row.canRecover ? 'restorable' : 'copy-only'}>
              {row.canRecover ? '可恢复' : '需另存'}</span></span>
            <strong>《{row.work.title}》 · {row.document}</strong>
            <span>{chapterName(row)}</span>
          </button>)}
        </nav>}
        <div className="recovery-body" key={entry.key}>
          {multiple && <div className="recovery-document">
            <span>草稿 {initial.get(entry.draft.id)}　{entry.document} · {chapterName(entry)}</span>
            <button ref={backupButton} className="subtle" data-testid="recovery-backup" disabled={!choosing}
              onClick={() => void resolve('backup')}>仅备份 TXT</button>
          </div>}
          <dl className="recovery-details">
            <div><dt>作品</dt><dd>{entry.work.title}</dd></div>
            <div><dt>章节</dt><dd>{entry.chapter.title}</dd></div>
            <div><dt>草稿记录时间</dt><dd>{new Date(entry.draft.createdAt).toLocaleString('zh-CN', { hour12: false })}</dd></div>
            <div><dt>版本</dt><dd>草稿基线 {entry.draft.baseRevision} · 当前磁盘 {entry.work.revision}</dd></div>
          </dl>
          {!entry.canRecover && <p className="recovery-conflict">草稿基线或章节状态与磁盘不匹配，无法直接恢复。你可以先将草稿另存为 TXT，或继续使用磁盘正文。</p>}
          <DeferredComparison left={entry.chapter.text} right={entry.draft.text} leftLabel="当前磁盘正文" rightLabel="待恢复草稿全文" />
        </div>
      </div>
      <div className="recovery-controls">
        {notice && <p role="status" className="recovery-notice">{notice}</p>}
        {(error || current?.error) && <p className="form-error" role="alert">{error || current?.error}
          {unresolved && ' 上次操作的结果尚未确认。请重试原操作，或稍后重新打开项目核对。'}</p>}
        {confirmation && !unresolved && <p id={promptId} className="recovery-prompt">
          {multiple && <strong>草稿 {initial.get(entry.draft.id)} · 《{entry.work.title}》{chapterName(entry)}　</strong>}
          {confirmation === 'recover'
            ? '确认恢复这份草稿？本章将使用上方的待恢复草稿全文。'
            : '确认继续使用磁盘正文？本章将保留磁盘内容，这份待恢复草稿将被移除。'}
          {affected > 0 && <span>恢复后，同一文稿另有 {affected} 份草稿将无法直接恢复，仍会保留供另存。可返回对照，先逐份选择「仅备份 TXT」。</span>}
        </p>}
        {!confirmation && !unresolved && <p className="form-hint">
          {multiple && '「仅备份 TXT」会保留待处理草稿。'}另存成功后会移除这份草稿，保留磁盘正文。稍后处理会保留待处理草稿并返回项目库。
        </p>}
        <div className="actions">
          {unresolved ? <>
            <button disabled={locked} onClick={later}>稍后处理</button>
            <button ref={retry} data-testid="recovery-retry" disabled={locked}
              onClick={() => void resolve(unresolved)}>重试原操作</button>
          </> : confirmation ? <>
            <button ref={cancel} data-testid="recovery-cancel" disabled={locked}
              onClick={() => {
                setDecision(undefined)
                requestAnimationFrame(() => (confirmation === 'recover' ? recoverButton : diskButton).current?.focus())
              }}>返回对照</button>
            <button data-testid="recovery-confirm" className={confirmation === 'disk' ? 'danger' : 'primary'}
              aria-describedby={promptId} disabled={locked || (confirmation === 'recover' && !entry.canRecover)}
              onClick={() => void resolve(confirmation)}>
              {confirmation === 'recover' ? '确认恢复草稿' : '确认使用磁盘正文'}
            </button>
          </> : <>
            <button data-testid="recovery-later" disabled={locked} onClick={later}>稍后处理</button>
            <button ref={copyButton} data-testid="recovery-copy" disabled={locked} onClick={() => void resolve('copy')}>
              {multiple ? '另存 TXT 并移除草稿' : '另存草稿为 TXT'}
            </button>
            <button ref={diskButton} data-testid="recovery-disk" disabled={locked} onClick={() => ask('disk')}>继续使用磁盘正文</button>
            <button ref={recoverButton} data-testid="recovery-use" className="primary" disabled={locked || !entry.canRecover}
              onClick={() => ask('recover')}>恢复草稿</button>
          </>}
        </div>
      </div>
    </>}
  </dialog>
}
