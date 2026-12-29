// Line numbers follow the editor's LF view, including empty and trailing
// lines. Columns follow the same Unicode scalar convention as the status bar.
const graphemes = typeof Intl.Segmenter === 'function'
  ? new Intl.Segmenter('zh', { granularity: 'grapheme' })
  : undefined

export function graphemeAt(text: string, offset: number) {
  return graphemes?.segment(text).containing(offset)
}

// Between two ordinary chars the boundary is certain without segmenting
// an entire chapter. Never infer it from just one side (e.g. 甲 + VS16).
function ordinary(code: number) {
  return code <= 0x7f || (code >= 0x3400 && code <= 0x9fff)
}

// A DOM Range inside a grapheme can report a different offset from the
// insertion/deletion point used by the browser's native editor.
export function isCaretBoundary(text: string, offset: number) {
  if (!Number.isSafeInteger(offset) || offset < 0 || offset > text.length) return false
  if (!offset || offset === text.length) return true
  const left = text.charCodeAt(offset - 1), right = text.charCodeAt(offset)
  if (left === 13 && right === 10) return false
  if (left === 10 || left === 13 || right === 10 || right === 13 || (ordinary(left) && ordinary(right))) return true
  return graphemeAt(text, offset)?.index === offset
}

function scalarCount(text: string, start: number, end: number) {
  let count = 0
  for (let i = start; i < end; count++) i += text.codePointAt(i)! > 0xffff ? 2 : 1
  return count
}

export function lineCount(text: string) {
  let count = 1
  for (let i = text.indexOf('\n'); i >= 0; i = text.indexOf('\n', i + 1)) count++
  return count
}

export function locateLine(text: string, input: string) {
  const normalized = input.trim().replace(/[０-９]/gu, c => String(c.charCodeAt(0) - 0xff10))
  const parsed = /^(\d{1,10})(?:\s*[:：]\s*(\d{1,10}))?$/u.exec(normalized)
  const line = Number(parsed?.[1])
  const column = Number(parsed?.[2] ?? 1)
  if (!line || !column) return { error: '请输入从 1 开始的行号，或用冒号分隔行号和列号。' }
  let start = 0
  for (let i = 1; i < line; i++) {
    const newline = text.indexOf('\n', start)
    if (newline < 0) return { error: '本章只有 ' + i + ' 行。' }
    start = newline + 1
  }
  const newline = text.indexOf('\n', start)
  const end = newline < 0 ? text.length : newline
  let offset = start
  for (let c = 1; c < column; c++) {
    if (offset >= end) return { error: '第 ' + line + ' 行最多可定位到第 ' + c + ' 列。' }
    offset += text.codePointAt(offset)! > 0xffff ? 2 : 1
  }
  const segments = graphemes?.segment(text.slice(start, end))
  const here = offset - start
  if (offset > start && offset < end) {
    const glyph = segments?.containing(here)
    if (!glyph) return { error: '当前环境无法核对组合字符，请转到行首或行尾。' }
    if (glyph.index !== here) {
      const left = column - scalarCount(text, start + glyph.index, offset)
      const right = column + scalarCount(text, offset, start + glyph.index + glyph.segment.length)
      return { error: '该列在组合字符中间，请转到第 ' + left + ' 列或第 ' + right + ' 列。' }
    }
  }
  // Show whole graphemes only. Omit a cluster crossing a preview edge if
  // including it would unbound the preview (e.g. a long run of combining marks).
  const edge = (index: number, left: boolean) => {
    if (index <= 0) return start
    if (index >= end - start) return end
    const glyph = segments?.containing(index)
    if (!glyph) return offset
    const last = glyph.index + glyph.segment.length
    if (glyph.index === index) return start + index
    if (left) return start + (index - glyph.index <= 2 ? glyph.index : last)
    return start + (last - index <= 2 ? last : glyph.index)
  }
  const from = edge(here - 18, true)
  const to = edge(here + 24, false)
  return {
    line, column, offset,
    before: (from > start ? '…' : '') + text.slice(from, offset),
    after: text.slice(offset, to) + (to < end ? '…' : ''),
  }
}
