import { useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { FileAdoption } from './fileAdoption'
import { fileExcerpt } from './fileCompareModel'
import { filePosition } from './fileCompareSource'
import { MarkedText, codePoints } from './MarkedText'
import type { Work } from './native'

interface Props {
  edit: FileAdoption
  work: Work
  fileName: string
  closeNotice: string
  cancel: () => void
  confirm: (current: () => boolean) => Promise<boolean>
}

// Use the same chapter context on both sides. Only the marked span changes.
// The source file may contain other differences immediately beside this one.
function Preview({ label, text, context, codes }: {
  label: string; text: string; context: ReturnType<typeof fileExcerpt>; codes: boolean
}) {
  const body = useRef<HTMLDivElement>(null)
  const mark = useRef<HTMLElement>(null)
  useLayoutEffect(() => {
    const box = body.current!
    const show = () => { box.scrollTop = Math.max(0, mark.current!.offsetTop - box.clientHeight / 3) }
    const observer = new ResizeObserver(show)
    observer.observe(box)
    show()
    return () => observer.disconnect()
  }, [])
  return <section className="adoption-passage" aria-label={label}>
    <strong>{label}</strong>
    <div className="compare-excerpt" ref={body} tabIndex={0}>
      {context.leading && '…'}{context.before}
      <mark ref={mark} data-empty={text ? undefined : '此处为空'}><MarkedText text={text}/></mark>
      {context.after}{context.trailing && '…'}
    </div>
    {codes && <code className="compare-codes" dir="ltr" tabIndex={0}>{text ? codePoints(text) : '无字符'}</code>}
  </section>
}

export function AdoptionDialog({ edit, work, fileName, closeNotice, cancel, confirm }: Props) {
  const { target: { chapter }, rawStart, removed, inserted } = edit
  const { context, line, column } = useMemo(() => ({
    context: fileExcerpt(chapter.text, rawStart, rawStart + removed.length),
    ...filePosition(chapter.text, rawStart),
  }), [chapter, rawStart, removed])
  const number = work.chapters.filter(c => !c.archived).findIndex(c => c.id === chapter.id) + 1
  const verb = !removed ? '插入' : !inserted ? '删除' : '替换'
  const dialog = useRef<HTMLDialogElement>(null)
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
    dismiss.current?.focus()
    return () => { active.current = false; el.close() }
  }, [])
  useLayoutEffect(() => {
    if (failed) submit.current?.focus({ preventScroll: true })
  }, [failed])
  function close() {
    if (!active.current && !composing.current) cancel()
  }
  async function apply() {
    if (active.current || composing.current || !dialog.current?.open) return
    active.current = true
    setBusy(true)
    setFailed(false)
    const current = () => active.current && !!dialog.current?.open && !composing.current
    try {
      if (await confirm(current)) return
    } catch {
      // Do not render a native error that could include a path or manuscript.
    }
    if (!dialog.current?.open) return
    active.current = false
    setBusy(false)
    setFailed(true)
  }
  return <dialog ref={dialog} className="file-adoption" aria-labelledby={title} aria-describedby={description}
    onCompositionStartCapture={() => { composing.current = true }}
    onCompositionEndCapture={() => { composing.current = false }}
    onCancel={e => { e.preventDefault(); close() }}
    onKeyDownCapture={e => {
      if (['Escape', 'Enter', ' '].includes(e.key) &&
          (composing.current || e.nativeEvent.isComposing || e.keyCode === 229 || e.repeat)) {
        e.preventDefault()
        e.stopPropagation()
      }
    }}>
    <header className="compare-head">
      <div><h2 id={title}>确认采纳此处</h2>
        <p title={chapter.title}>第 {number} 章 · <bdi>{chapter.title}</bdi></p>
      </div>
      <button type="button" aria-pressed={codes} disabled={busy} onClick={() => setCodes(!codes)}>字符编码</button>
    </header>
    <div className="adoption-content">
      <div className="adoption-source">
        <strong>第 {line} 行 · 第 {column} 列</strong>
        <bdi title={fileName}>{fileName}</bdi>
      </div>
      <Preview label="采纳前" text={removed} context={context} codes={codes}/>
      <Preview label="采纳后" text={inserted} context={context} codes={codes}/>
      <p id={description}>仅{verb}标记处并自动保存。继续编辑或切换章节前可撤销。外部文件不变。</p>
    </div>
    <footer>
      {failed ? <p role="alert">未能核实最新正文，本次未采纳。请重试，或取消后重新对照。</p>
        : (busy || closeNotice) && <p role="status">{busy ? '正在核对已保存正文…' : closeNotice}</p>}
      <div className="actions">
        <button type="button" ref={dismiss} disabled={busy} onClick={close}>取消</button>
        <button type="button" ref={submit} className="primary" disabled={busy} onClick={apply}>确认采纳</button>
      </div>
    </footer>
  </dialog>
}
