import { useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { AdoptionEdit } from './adoptionEdit'
import { rewriteIssue, type planFileRewrite } from './fileAdoption'
import { fileExcerpt } from './fileCompareModel'
import { filePosition } from './fileCompareSource'
import { MarkedExcerpt, codePoints } from './MarkedText'
import { RewriteInput } from './RewriteInput'
import type { Work } from './native'

interface Props {
  edit: AdoptionEdit
  work: Work
  fileName: string
  closeNotice: string
  cancel: () => void
  rewrite?: (draft: string) => ReturnType<typeof planFileRewrite>
  confirm: (edit: AdoptionEdit, current: () => boolean) => Promise<boolean>
}

// Use the same chapter context on both sides. Only the marked span changes.
// The source file may contain other differences immediately beside this one.
function Preview({ label, text, context, codes }: {
  label: string; text: string; context: ReturnType<typeof fileExcerpt>; codes: boolean
}) {
  const [hint, setHint] = useState('')
  return <section className="adoption-passage">
    <div className="adoption-caption">
      <strong>{label}</strong>
      <small title="按标记处的 Unicode 码点计算，CRLF 计为两个字符。">{Array.from(text).length} 个字符</small>
      {hint && <span>{hint}</span>}
    </div>
    <MarkedExcerpt context={context} text={text} label={label + '正文'} onClip={setHint}/>
    {codes && <code className="compare-codes" dir="ltr" tabIndex={0}>{text ? codePoints(text) : '无字符'}</code>}
  </section>
}

export function AdoptionDialog({ edit, work, fileName, closeNotice, cancel, rewrite, confirm }: Props) {
  const { target: { chapter }, rawStart, removed, inserted } = edit
  const { context, line, column } = useMemo(() => ({
    context: fileExcerpt(chapter.text, rawStart, rawStart + removed.length),
    ...filePosition(chapter.text, rawStart),
  }), [chapter, rawStart, removed])
  const number = work.chapters.filter(c => !c.archived).findIndex(c => c.id === chapter.id) + 1
  const verb = !removed ? '插入' : !inserted ? '删除' : '替换'
  const dialog = useRef<HTMLDialogElement>(null)
  const field = useRef<HTMLTextAreaElement>(null)
  const firstEdit = useRef(true)
  const back = useRef<HTMLButtonElement>(null)
  const [draft, setDraft] = useState(inserted)
  const [preview, setPreview] = useState<AdoptionEdit>()
  const [warning, setWarning] = useState('')
  const editing = !!rewrite && !preview
  const issue = editing ? warning || rewriteIssue(removed, draft) : undefined
  const dismiss = useRef<HTMLButtonElement>(null)
  const submit = useRef<HTMLButtonElement>(null)
  const title = useId()
  const description = useId()
  const composing = useRef(false)
  const active = useRef(false)
  const [busy, setBusy] = useState(false)
  const [failed, setFailed] = useState(false)
  const [codes, setCodes] = useState(false)
  useLayoutEffect(() => {
    const el = dialog.current!
    el.showModal()
    // All actions are disabled during verification and focus may be on
    // document.body. Repeated native cancel events can be non-cancelable.
    function guardEscape(event: KeyboardEvent) {
      if (el.open && active.current && event.key === 'Escape') {
        event.preventDefault()
        event.stopPropagation()
      }
    }
    document.addEventListener('keydown', guardEscape, true)
    return () => {
      document.removeEventListener('keydown', guardEscape, true)
      active.current = false
      el.close()
    }
  }, [])
  useLayoutEffect(() => {
    if (editing) {
      field.current?.focus()
      if (firstEdit.current) field.current?.select()
      firstEdit.current = false
    } else {
      // Previewing a draft must not put focus on a write action.
      const safe = back.current ?? dismiss.current
      safe?.focus({ preventScroll: true })
    }
  }, [editing])
  useLayoutEffect(() => {
    if (failed) submit.current?.focus({ preventScroll: true })
  }, [failed])
  function close() {
    if (!active.current && !composing.current) cancel()
  }
  function showPreview() {
    if (!rewrite || !editing || issue || active.current || composing.current ||
        !dialog.current?.open) return
    const result = rewrite(draft)
    if (result.plan) setPreview(result.plan)
    else {
      setWarning(result.reason)
      field.current?.focus()
    }
  }
  async function apply() {
    if (editing || active.current || composing.current || !dialog.current?.open) return
    active.current = true
    setBusy(true)
    setFailed(false)
    const current = () => active.current && !!dialog.current?.open && !composing.current
    try {
      if (await confirm(preview ?? edit, current)) return
    } catch {
      // Do not render a native error that could include a path or manuscript.
    }
    if (!dialog.current?.open) return
    active.current = false
    setBusy(false)
    setFailed(true)
  }
  return <dialog ref={dialog} className={'file-adoption' + (editing ? ' rewriting' : '')}
    aria-labelledby={title} aria-describedby={editing ? undefined : description}
    onCompositionStartCapture={() => { composing.current = true }}
    onCompositionEndCapture={() => { composing.current = false }}
    onPointerDownCapture={event => {
      if (composing.current && event.target instanceof HTMLButtonElement) event.preventDefault()
    }}
    onMouseDownCapture={event => {
      // The second press can land on Confirm when the preview resizes.
      // Block the focus change as well as the click, but keep word selection.
      if (event.detail > 1 && (event.target === event.currentTarget ||
          event.target instanceof HTMLButtonElement)) event.preventDefault()
    }}
    onClickCapture={event => {
      if (event.target instanceof HTMLButtonElement && (composing.current || event.detail > 1)) {
        event.preventDefault()
        event.stopPropagation()
      }
    }}
    onCancel={e => { e.preventDefault(); close() }}
    onKeyDownCapture={e => {
      if (e.target === field.current && e.key !== 'Escape') return
      if (['Escape', 'Enter', ' '].includes(e.key) &&
          (composing.current || e.nativeEvent.isComposing || e.keyCode === 229 || e.repeat)) {
        e.preventDefault()
        e.stopPropagation()
      }
    }}>
    <header className="compare-head">
      <div><h2 id={title}>{editing ? '自行改写此处' : preview ? '确认改写此处' : '确认采纳此处'}</h2>
        <p title={chapter.title}>第 {number} 章 · <bdi>{chapter.title}</bdi></p>
      </div>
      <button type="button" aria-pressed={codes} disabled={busy} onClick={() => setCodes(!codes)}>字符编码</button>
    </header>
    <div className="adoption-content">
      <div className="adoption-source">
        <strong>第 {line} 行 · 第 {column} 列</strong>
        <bdi title={fileName}>{fileName}</bdi>
      </div>
      {editing && <div className="rewrite-sources">
        <Preview label="原文" text={removed} context={context} codes={codes}/>
        <Preview label="外部稿" text={inserted} context={context} codes={codes}/>
      </div>}
      {/* Keep the selection and native undo history across previews. */}
      {rewrite && <RewriteInput field={field} hidden={!editing} edit={edit} draft={draft} issue={issue}
        change={text => { setDraft(text); setWarning('') }} reject={setWarning}/>}
      {!editing && <>
        <Preview label={preview ? '改写前' : '采纳前'} text={removed} context={context} codes={codes}/>
        <Preview label={preview ? '改写后' : '采纳后'} text={preview?.inserted ?? inserted} context={context} codes={codes}/>
        <p id={description}>仅{preview ? '改写' : verb}标记处并自动保存。继续编辑或切换章节前可撤销。外部文件不变。</p>
      </>}
    </div>
    <footer>
      {failed ? <p role="alert">未能核实最新正文，本次未{preview ? '改写' : '采纳'}。请重试，或取消后重新对照。</p>
        : (busy || closeNotice) && <p role="status">{busy ? '正在核对已保存正文…' : closeNotice}</p>}
      <div className="actions">
        <button type="button" ref={dismiss} disabled={busy} onClick={close}>取消</button>
        {preview && <button type="button" ref={back} disabled={busy}
          onClick={() => { setFailed(false); setPreview(undefined) }}>返回修改</button>}
        {editing ? <button key="preview" type="button" className="primary" disabled={!!issue}
          onClick={showPreview}>预览改写</button>
          : <button key="confirm" type="button" ref={submit} className="primary" disabled={busy}
            onClick={apply}>{preview ? '确认改写' : '确认采纳'}</button>}
      </div>
    </footer>
  </dialog>
}
