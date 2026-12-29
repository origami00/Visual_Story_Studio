import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Dialog } from './UI'
import { captureViewport, cursorOf, restoreViewport, type Viewport } from './Manuscript'
import { editorText } from './lineEndings'
import { lineCount, locateLine } from './lineLocation'
import type { Writer } from './useWriter'
import './line-jump.css'

type Target = { area: HTMLTextAreaElement; text: string; line: number; column: number; viewport: Viewport }

function JumpForm({ target, busy, close }: {
  target: Target; busy: boolean; close: (offset?: number) => void
}) {
  const [query, change] = useState(target.line + ':' + target.column)
  const composing = useRef(false)
  const input = useRef<HTMLInputElement>(null)
  const lines = useMemo(() => lineCount(target.text), [target.text])
  const point = useMemo(() => locateLine(target.text, query), [target.text, query])
  useLayoutEffect(() => {
    if (busy) return
    // Cancelling a native close after an unsuccessful save re-enables this
    // field. The second dialog may have restored focus to the page body.
    const frame = requestAnimationFrame(() => {
      const field = input.current
      if (document.activeElement === document.body && field?.closest('dialog[open]') &&
          document.querySelectorAll('dialog[open]').length === 1) field.focus({ preventScroll: true })
    })
    return () => cancelAnimationFrame(frame)
  }, [busy])
  return <Dialog title="转到行列" close={() => { if (!composing.current) close() }} busy={busy}>
    <form onSubmit={event => {
      event.preventDefault()
      if (!busy && !composing.current && point.offset !== undefined) close(point.offset)
    }}>
      <label className="form-row"><span>行号或行列</span>
        <input ref={input} value={query} maxLength={32} spellCheck={false} autoComplete="off" disabled={busy}
          aria-describedby="line-help line-preview" aria-invalid={!!point.error}
          onFocus={event => event.currentTarget.select()} onChange={event => change(event.target.value)}
          onCompositionStart={() => { composing.current = true }}
          onCompositionEnd={() => { composing.current = false }}
          onKeyDown={event => {
            if ((event.key === 'Enter' || event.key === 'Escape') &&
                (composing.current || event.nativeEvent.isComposing || event.keyCode === 229)) {
              event.preventDefault()
              event.stopPropagation()
            }
          }}/>
      </label>
      <p className="form-hint" id="line-help">本章共 {lines} 行，自动换行不计。输入 12 转到第 12 行，输入 12:3 转到该行第 3 列。</p>
      <div className="line-preview" id="line-preview" role="status">
        {point.error ? <span className="form-error">{point.error}</span> : <>
          <span>第 {point.line} 行 · 第 {point.column} 列</span>
          <p>{point.before}<i aria-hidden="true"/>{point.after}
            {!point.before && !point.after && <span>空行</span>}
          </p>
        </>}
      </div>
      <div className="actions">
        <button type="button" disabled={busy} onClick={() => close()}>取消</button>
        <button type="submit" className="primary" disabled={busy || !!point.error}>转到此处</button>
      </div>
    </form>
  </Dialog>
}

function matches(writer: Writer, area: HTMLTextAreaElement, text: string) {
  const doc = writer.currentDocument()
  const chapter = doc?.work.chapters.find(c => c.id === doc.chapterId && !c.archived)
  return doc && chapter && writer.field.current === area && area.isConnected && area.clientWidth &&
    !area.closest('[inert],[hidden]') && !writer.composing.current &&
    area.dataset.document === chapter.id && area.dataset.view === String(doc.view) &&
    area.value === text && editorText(chapter.text) === text
}

function moveCaret(area: HTMLTextAreaElement, offset: number) {
  area.setSelectionRange(offset, offset)
  const mirror = area.parentElement?.querySelector<HTMLElement>('.prose.mirror')
  if (!mirror) return
  // A trailing zero-width character gives the final empty line a measurable
  // box. Leave the manuscript mirror available for search and layout changes.
  const ruler = mirror.cloneNode(false) as HTMLElement
  ruler.style.width = area.clientWidth + 'px'
  const text = document.createTextNode(area.value + '\u200b')
  ruler.append(text)
  mirror.after(ruler)
  try {
    const range = document.createRange()
    range.setStart(text, offset)
    range.setEnd(text, offset + (text.data.codePointAt(offset)! > 0xffff ? 2 : 1))
    const top = range.getBoundingClientRect().top - ruler.getBoundingClientRect().top
    area.scrollTop = Math.max(0, top - area.clientHeight * .35)
  } finally { ruler.remove() }
  area.dispatchEvent(new Event('select', { bubbles: true }))
}

export function useLineJump(writer: Writer, closeFind: () => void) {
  const [target, setTarget] = useState<Target>()
  const pending = useRef<{ source: Target; offset?: number } | undefined>(undefined)

  function open(area = writer.field.current) {
    if (target || writer.busy || writer.composing.current) return
    if (area && area !== writer.field.current) area.focus({ preventScroll: true })
    if (!area || !matches(writer, area, area.value)) {
      writer.notice('请先返回正在编辑的正文，再转到指定行。')
      return
    }
    const { line, column } = cursorOf(area)
    closeFind()
    setTarget({ area, text: area.value, line, column, viewport: captureViewport(area) })
  }

  function close(offset?: number) {
    if (!target || writer.busy || writer.blockedExit) return
    pending.current = { source: target, offset }
    setTarget(undefined)
  }

  useLayoutEffect(() => {
    if (!pending.current || target) return
    const { source: { area, text, viewport }, offset } = pending.current
    pending.current = undefined
    if (writer.busy || document.querySelector('dialog[open]') || !matches(writer, area, text)) return
    area.focus({ preventScroll: true })
    if (document.activeElement !== area || area.readOnly || !matches(writer, area, text)) return
    if (offset === undefined) restoreViewport(area, viewport)
    else moveCaret(area, offset)
  }, [target, writer])

  return {
    open, visible: !!target,
    dialog: target && <JumpForm target={target} busy={!!writer.busy || !!writer.blockedExit} close={close}/>,
  }
}
