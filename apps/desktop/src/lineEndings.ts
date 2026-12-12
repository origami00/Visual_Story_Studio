// DOM offsets always refer to LF text. Keep untouched line breaks byte-for-byte
// in the document, including before a suffix containing repeated blank lines.
export function editorText(text: string): string {
  return text.includes('\r') ? text.replace(/\r\n?/g, '\n') : text
}

export function applyEditorChange(original: string, value: string): string {
  if (!original.includes('\r')) return value
  const before = editorText(original)
  if (before === value) return original
  let left = 0
  let from = 0
  while (left < before.length && before[left] === value[left]) {
    from += original[from] === '\r' && original[from + 1] === '\n' ? 2 : 1
    left++
  }
  let right = before.length
  let until = original.length
  let end = value.length
  while (right > left && end > left && before[right - 1] === value[end - 1]) {
    until -= original[until - 1] === '\n' && original[until - 2] === '\r' ? 2 : 1
    right--
    end--
  }
  const eol = original.match(/\r\n?|\n/)![0]
  const inserted = value.slice(left, end).replace(/\n/g, eol)
  const merged = original.slice(0, from) + inserted + original.slice(until)
  // A cut can put a lone CR next to LF. Never collapse two author-visible lines.
  return editorText(merged) === value ? merged : value
}
