// Line numbers follow the editor's LF view, including empty and trailing
// lines. Columns follow the same Unicode scalar convention as the status bar.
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
  // Bound the preview without splitting a supplementary character or
  // materializing a long unwrapped paragraph as a character array.
  let from = Math.max(start, offset - 18)
  let to = Math.min(end, offset + 24)
  if (from > start && /[\uDC00-\uDFFF]/u.test(text[from])) from--
  if (to < end && /[\uDC00-\uDFFF]/u.test(text[to])) to++
  return {
    line, column, offset,
    before: (from > start ? '…' : '') + text.slice(from, offset),
    after: text.slice(offset, to) + (to < end ? '…' : ''),
  }
}
