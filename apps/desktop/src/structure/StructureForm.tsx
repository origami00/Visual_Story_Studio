import { useId, useLayoutEffect, useRef, useState, type ReactNode } from 'react'

interface Props {
  title: string
  submit: string
  onSubmit: () => Promise<void>
  onDismiss: () => void
  children: ReactNode
  protect?: boolean
  forceProtect?: boolean
  danger?: boolean
}

export function StructureForm({ title, submit, onSubmit, onDismiss, children, protect = true, forceProtect = false, danger = false }: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const heading = useRef<HTMLHeadingElement>(null)
  const submitting = useRef(false)
  const composing = useRef(false)
  const [busy, setBusy] = useState(false)
  const [dirty, setDirty] = useState(false)
  const [discard, setDiscard] = useState(false)
  const [error, setError] = useState('')
  const titleId = useId()
  useLayoutEffect(() => {
    const el = dialog.current!
    el.showModal()
    const first = el.querySelector<HTMLElement>('input:not([type=checkbox]), textarea, select')
    const initial = first ?? heading.current
    initial?.focus()
    return () => el.close()
  }, [])

  function dismiss() {
    if (submitting.current || composing.current) return
    if ((dirty || forceProtect) && protect) setDiscard(true)
    else onDismiss()
  }
  return <dialog ref={dialog} className="structure-form" aria-labelledby={titleId}
    onCancel={e => { e.preventDefault(); dismiss() }}
    onKeyDownCapture={e => {
      if ((e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229 || composing.current) &&
          (e.key === 'Enter' || e.key === 'Escape')) e.stopPropagation()
    }}
    onCompositionStart={() => { composing.current = true }}
    onCompositionEnd={() => { composing.current = false }}>
    <h3 id={titleId} tabIndex={-1} ref={heading}>{title}</h3>
    <form onChange={() => setDirty(true)} onSubmit={async e => {
      e.preventDefault()
      if (submitting.current || composing.current || discard) return
      submitting.current = true
      setBusy(true)
      setError('')
      try {
        await onSubmit()
        onDismiss()
      } catch (cause) { setError(cause instanceof Error ? cause.message : String(cause)) }
      finally { submitting.current = false; setBusy(false) }
    }}>
      <fieldset disabled={busy || discard} className="structure-fields"
        onClick={e => { if ((e.target as HTMLElement).closest('button[type=button]')) setDirty(true) }}>{children}</fieldset>
      {error && <p role="alert" className="structure-error">{error}</p>}
      {discard ? <div key="discard" role="alert" className="structure-discard">
        <span>关闭后将丢弃本次修改。</span>
        <button type="button" onClick={e => { e.preventDefault(); setDiscard(false) }}>继续编辑</button>
        <button type="button" onClick={onDismiss}>丢弃修改</button>
      </div> : <div key="actions" className="structure-actions">
        <button type="button" disabled={busy} onClick={dismiss}>取消</button>
        <button type="submit" className={danger ? 'danger' : 'primary'} disabled={busy}>{busy ? '正在保存…' : submit}</button>
      </div>}
    </form>
  </dialog>
}
