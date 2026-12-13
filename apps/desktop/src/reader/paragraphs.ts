import { editorText } from '../lineEndings'

export type Span = { start: number; end: number }

// Keep indentation in the selected paragraph. Only nonblank lines receive a
// paragraph number, just like the writing pane's character/paragraph counter.
export function paragraphs(source: string): Span[] {
  const text = editorText(source)
  const result: Span[] = []
  let start = 0
  for (;;) {
    const newline = text.indexOf('\n', start)
    const end = newline === -1 ? text.length : newline
    if (/\S/u.test(text.slice(start, end))) result.push({ start, end })
    if (newline === -1) return result
    start = end + 1
  }
}

// In a blank gap, prefer the following paragraph. At EOF keep the last one.
export function paragraphAt(list: Span[], caret: number): number {
  let lo = 0, hi = list.length
  while (lo < hi) {
    const mid = (lo + hi) >>> 1
    if (list[mid].end < caret) lo = mid + 1
    else hi = mid
  }
  return Math.min(lo + 1, list.length)
}

export type Quote = { start: number; quote: string }

function atBoundary(text: string, pos: number) {
  return Number.isSafeInteger(pos) && pos >= 0 && pos <= text.length &&
    !(pos > 0 && /[\uDC00-\uDFFF]/.test(text.charAt(pos)))
}

// Locate by LF-normalized UTF-16 units, as used by the native textarea.
// Rust checks the quoted text again against the authoritative saved block.
export function captureSelection(source: string, start: number, end: number): Quote {
  const text = editorText(source)
  if (!atBoundary(text, start) || !atBoundary(text, end) || start > end)
    throw new Error('选区已变化，请重新选择正文。')
  if (start === end) {
    const caret = start
    const list = paragraphs(text)
    const span = list[paragraphAt(list, start) - 1]
    if (!span) throw new Error('本章还没有可以标记的正文。')
    start = span.start
    end = span.end
    // A very long unbroken paragraph still supports a bookmark at the caret.
    if (end - start > 4096) {
      const point = Math.max(start, Math.min(end - 96, caret - 48))
      start = atBoundary(text, point) ? point : point - 1
      end = atBoundary(text, start + 96) ? start + 96 : start + 95
    }
  }
  const quote = text.slice(start, end)
  if (!quote.trim()) throw new Error('请选中非空白的正文。')
  if (quote.length > 4096) throw new Error('选区过长，请缩小到 4096 个 UTF-16 单元以内。')
  return { start, quote }
}
