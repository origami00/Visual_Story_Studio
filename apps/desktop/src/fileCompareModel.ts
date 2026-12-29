import { fileBoundary, type FileDifference } from './fileDifferences'

export interface FileComparison {
  ranges: FileDifference[]
  truncated: boolean
}

// Verify the unchanged gaps as well as the ranges, including the tail when
// the worker groups remaining edits. A partial answer can never mean equality.
export function checkedComparison(input: unknown, text: string, other: string): FileComparison {
  const invalid = new Error('未能核实对照结果，请重新选择稿件。')
  const { ranges, truncated } = (input ?? {}) as Partial<FileComparison>
  if (typeof truncated !== 'boolean' || !Array.isArray(ranges) || ranges.length > 100 ||
      (truncated && ranges.length !== 100) || (text === other) !== !ranges.length) throw invalid
  if (!ranges.length) return { ranges, truncated }
  const left = fileBoundary(text), right = fileBoundary(other)
  const valid = (position: number, size: number, edge: typeof left) =>
    Number.isSafeInteger(position) && position >= 0 && position <= size && edge(position, false) === position
  let a = 0, b = 0
  for (const range of ranges) {
    if (!range) throw invalid
    const { start, end, otherStart, otherEnd } = range
    if (!valid(start, text.length, left) || !valid(end, text.length, left) ||
        !valid(otherStart, other.length, right) || !valid(otherEnd, other.length, right) ||
        start < a || otherStart < b || end < start || otherEnd < otherStart ||
        (range !== ranges[0] && start === a) ||
        text.slice(a, start) !== other.slice(b, otherStart) ||
        text.slice(start, end) === other.slice(otherStart, otherEnd)) throw invalid
    a = end
    b = otherEnd
  }
  if (text.slice(a) !== other.slice(b)) throw invalid
  // A valid reconstruction alone could select a matching prefix in the editor.
  // The first range must begin at the first differing grapheme on either side.
  let i = ranges[0].start
  while (i < text.length && i < other.length && text.charCodeAt(i) === other.charCodeAt(i)) i++
  if (Math.min(left(i, false), right(i, false)) !== ranges[0].start) throw invalid
  return { ranges, truncated }
}

// Only materialize a small window around the active difference. Never split
// an emoji, a combining sequence or CRLF to fit the preview.
export function fileExcerpt(text: string, start: number, end: number) {
  const cut = fileBoundary(text)
  const from = cut(Math.max(0, start - 72), true)
  const until = end - start > 144 ? cut(start + 144, false) : end
  const to = until === end ? cut(Math.min(text.length, end + 72), false) : end
  return {
    before: text.slice(from, start), mark: text.slice(start, until), after: text.slice(end, to),
    leading: from > 0, shortened: until < end, trailing: to < text.length,
  }
}
