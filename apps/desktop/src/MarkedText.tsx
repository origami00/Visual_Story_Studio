import { useLayoutEffect, useRef } from 'react'
import { editorText } from './lineEndings'
import type { fileExcerpt } from './fileCompareModel'

const symbols: Record<string, string> = {
  '\r\n': 'CRLF', '\n': 'LF', '\r': 'CR', '\t': 'Tab', ' ': '·', '　': '全角空格',
  '\u00a0': '不换行空格', '\u200b': '零宽空格', '\ufeff': 'BOM',
}

export function codePoints(text: string) {
  return Array.from(text, ch => 'U+' + ch.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')).join(' ')
}

// Show whitespace without substituting another character in the copied text.
function MarkedText({ text }: { text: string }) {
  return text.split(/(\r\n|[\r\n\t \u3000\u00a0\u200b\ufeff])/u).map((piece, i) =>
    Object.hasOwn(symbols, piece) ? <span key={i} className="compare-space"
      data-symbol={symbols[piece]} aria-label={piece === ' ' ? '空格' : symbols[piece]}>{piece}</span> : piece)
}

export function MarkedExcerpt({ context, text = context.mark, testId, label, onClip }: {
  context: ReturnType<typeof fileExcerpt>
  text?: string
  testId?: string
  label?: string
  onClip?: (hint: string) => void
}) {
  const body = useRef<HTMLDivElement>(null)
  const mark = useRef<HTMLElement>(null)
  const { before, after, leading, trailing, shortened } = context
  useLayoutEffect(() => {
    const box = body.current!, focus = mark.current!
    function report() {
      if (!onClip) return
      const bounds = box.getBoundingClientRect(), selection = focus.getBoundingClientRect()
      const above = selection.top < bounds.top - 1
      const below = selection.bottom > bounds.bottom + 1
      onClip(above && below ? '上下滚动查看其余改动' : above ? '上方还有改动 ↑' : below ? '下方还有改动 ↓' : '')
    }
    // Scroll the snippet only. Long runs of line breaks must not move the dialog.
    function reveal() {
      box.scrollTop = Math.max(0, focus.offsetTop - box.clientHeight / 3)
      report()
    }
    reveal()
    const observer = new ResizeObserver(reveal)
    observer.observe(box)
    if (onClip) box.addEventListener('scroll', report)
    return () => {
      observer.disconnect()
      box.removeEventListener('scroll', report)
    }
  }, [context, onClip])
  // A lone CR is a line break in the editor. Normalize only the surrounding
  // text for display, leaving the marked raw characters and their codes intact.
  return <div className="compare-excerpt" ref={body} tabIndex={0} role={label ? 'region' : undefined} aria-label={label}>
    {leading && <span aria-hidden>…</span>}{editorText(before)}
    <mark ref={mark} data-testid={testId} data-empty={!text ? shortened ? '超长字符' : '此处为空' : undefined}>
      <MarkedText text={text}/>
    </mark>
    {editorText(after)}{(shortened || trailing) && <span aria-hidden>…</span>}
  </div>
}
