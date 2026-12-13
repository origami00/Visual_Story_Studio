import { useId, useLayoutEffect, useRef, useState } from 'react'
import { DeferredComparison } from './DeferredComparison'
import { Icon } from './Icons'
import type { RecoveryDraft } from './historyApi'
import { explain, type Chapter, type Work } from './native'
import './recovery-dialog.css'

type Choice = 'recover' | 'disk' | 'copy'
type Confirmation = Exclude<Choice, 'copy'>
interface RecoveryDialogProps {
  draft: RecoveryDraft
  work: Work
  chapter: Chapter
  busy: boolean
  onResolve: (action: Choice) => Promise<void>
  onLater: () => void
}

export function RecoveryDialog(props: RecoveryDialogProps) {
  return <DraftDialog key={props.draft.id} {...props} />
}

function DraftDialog({ draft, work, chapter, busy, onResolve, onLater }: RecoveryDialogProps) {
  const dialog = useRef<HTMLDialogElement>(null)
  const title = useRef<HTMLHeadingElement>(null)
  const cancel = useRef<HTMLButtonElement>(null)
  const recoverButton = useRef<HTMLButtonElement>(null)
  const diskButton = useRef<HTMLButtonElement>(null)
  const copyButton = useRef<HTMLButtonElement>(null)
  const originalChoice = useRef<Confirmation | null>(null)
  const inFlight = useRef(false)
  const [submitting, setSubmitting] = useState(false)
  const [confirmation, setConfirmation] = useState<Confirmation | null>(null)
  const [error, setError] = useState('')
  const headingId = useId()
  const promptId = useId()
  const locked = busy || submitting
  const canRecover = draft.canRestore && draft.baseRevision === work.revision &&
    draft.documentId === work.documentId && draft.chapterId === chapter.id && !chapter.archived

  useLayoutEffect(() => {
    const element = dialog.current!
    element.showModal()
    title.current?.focus()
    return () => element.close()
  }, [])

  useLayoutEffect(() => {
    if (confirmation) cancel.current?.focus()
    else if (originalChoice.current === 'recover') recoverButton.current?.focus()
    else if (originalChoice.current === 'disk') diskButton.current?.focus()
  }, [confirmation])

  useLayoutEffect(() => {
    if (error && !locked) (confirmation ? cancel : copyButton).current?.focus()
  }, [error, locked, confirmation])

  function ask(action: Confirmation) {
    if (locked || inFlight.current) return
    originalChoice.current = action
    setError('')
    setConfirmation(action)
  }

  function later() {
    if (!locked && !inFlight.current) onLater()
  }

  async function resolve(action: Choice) {
    if (locked || inFlight.current || (action === 'recover' && !canRecover)) return
    inFlight.current = true
    setSubmitting(true)
    setError('')
    try {
      await onResolve(action)
    } catch (cause) {
      setError(explain(cause))
    } finally {
      inFlight.current = false
      setSubmitting(false)
    }
  }

  return <dialog ref={dialog} className="modal recovery-dialog" data-testid="recovery-dialog"
    aria-labelledby={headingId} aria-busy={locked}
    onKeyDown={event => {
      event.stopPropagation()
      if (event.key === 'F5' || (event.ctrlKey && ['KeyW', 'KeyR', 'KeyP'].includes(event.code))) event.preventDefault()
    }}
    onCancel={event => { event.preventDefault(); later() }}>
    <div className="modal-title">
      <h2 id={headingId} ref={title} tabIndex={-1}>发现上次未保存的草稿</h2>
      <button className="tool" aria-label="稍后处理，返回项目库" title="稍后处理，返回项目库"
        disabled={locked} onClick={later}><Icon name="close" /></button>
    </div>
    <div className="recovery-body">
      <dl className="recovery-details">
        <div><dt>作品</dt><dd>{work.title}</dd></div>
        <div><dt>章节</dt><dd>{chapter.title}</dd></div>
        <div><dt>草稿记录时间</dt><dd>{new Date(draft.createdAt).toLocaleString('zh-CN', { hour12: false })}</dd></div>
        <div><dt>版本</dt><dd>草稿基线 {draft.baseRevision} · 当前磁盘 {work.revision}</dd></div>
      </dl>
      {!canRecover && <p className="recovery-conflict">草稿基线或章节状态与磁盘不匹配，无法直接恢复。你可以先将草稿另存为 TXT，或继续使用磁盘正文。</p>}
      <DeferredComparison left={chapter.text} right={draft.text} leftLabel="当前磁盘正文" rightLabel="待恢复草稿全文" />
    </div>
    <div className="recovery-controls">
      {error && <p className="form-error" role="alert">{error}</p>}
      {confirmation && <p id={promptId} className="recovery-prompt">
        {confirmation === 'recover'
          ? '确认恢复这份草稿？本章将使用上方的待恢复草稿全文。'
          : '确认继续使用磁盘正文？本章将保留磁盘内容，这份待恢复草稿将被移除。'}
      </p>}
      {!confirmation && <p className="form-hint">另存 TXT 成功后将继续使用磁盘正文。稍后处理会保留草稿并返回项目库。</p>}
      <div className="actions">
        {confirmation ? <>
          <button ref={cancel} data-testid="recovery-cancel" disabled={locked}
            onClick={() => { setError(''); setConfirmation(null) }}>返回对照</button>
          <button data-testid="recovery-confirm" className={confirmation === 'disk' ? 'danger' : 'primary'}
            aria-describedby={promptId} disabled={locked || (confirmation === 'recover' && !canRecover)}
            onClick={() => void resolve(confirmation)}>
            {confirmation === 'recover' ? '确认恢复草稿' : '确认使用磁盘正文'}
          </button>
        </> : <>
          <button data-testid="recovery-later" disabled={locked} onClick={later}>稍后处理</button>
          <button ref={copyButton} data-testid="recovery-copy" disabled={locked} onClick={() => void resolve('copy')}>另存草稿为 TXT</button>
          <button ref={diskButton} data-testid="recovery-disk" disabled={locked} onClick={() => ask('disk')}>继续使用磁盘正文</button>
          <button ref={recoverButton} data-testid="recovery-use" className="primary" disabled={locked || !canRecover}
            onClick={() => ask('recover')}>恢复草稿</button>
        </>}
      </div>
    </div>
  </dialog>
}
