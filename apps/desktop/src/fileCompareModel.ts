import { fileBoundary, type FileDifference } from './fileDifferences'
import { reviewSpanLimit as previewLimit } from './adoptionEdit'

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
      (truncated && ranges.length !== 100) || (text === other) !== (ranges.length === 0)) throw invalid
  if (!ranges.length) return { ranges, truncated }
  const left = fileBoundary(text), right = fileBoundary(other)
  const valid = (position: number, size: number, edge: typeof left) =>
    Number.isSafeInteger(position) && position >= 0 && position <= size && edge(position, false) === position
  let a = 0, b = 0
  for (const [index, range] of ranges.entries()) {
    if (!range) throw invalid
    const { start, end, otherStart, otherEnd } = range
    if (!valid(start, text.length, left) || !valid(end, text.length, left) ||
        !valid(otherStart, other.length, right) || !valid(otherEnd, other.length, right) ||
        start < a || otherStart < b || end < start || otherEnd < otherStart ||
        (index > 0 && start === a) ||
        text.slice(a, start) !== other.slice(b, otherStart) ||
        text.slice(start, end) === other.slice(otherStart, otherEnd)) throw invalid
    // Detect padded selections even on later pages. Repeated text makes
    // insertions and deletions ambiguous, so only check two-sided edits.
    if (start < end && otherStart < otherEnd && end - start <= previewLimit &&
        otherEnd - otherStart <= previewLimit && !(truncated && index === ranges.length - 1)) {
      const sameHead = text.slice(start, left(start + 1, true)) === other.slice(otherStart, right(otherStart + 1, true))
      const sameTail = text.slice(left(end - 1, false), end) === other.slice(right(otherEnd - 1, false), otherEnd)
      if (sameHead || sameTail) throw invalid
    }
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

// The reference is unchanged between reviews. Offsets in the editor and
// ordinal numbers can both move, especially after a manual rewrite. Use this
// position for navigation only, never as an edit range.
export function resumeDifference({ ranges, truncated }: FileComparison, offset: number) {
  const index = ranges.findIndex(r => r.otherStart >= offset || r.otherEnd > offset)
  if (index >= 0) return index
  // A deletion occupies a zero-width gap on the reference side. When it
  // becomes the last edit inside a grouped tail, that gap is its right edge.
  return truncated && ranges.at(-1)?.otherEnd === offset ? ranges.length - 1 : 0
}

// Only materialize a small window around the active difference. Never split
// an emoji, a combining sequence or CRLF to fit the preview.
export function fileExcerpt(text: string, start: number, end: number) {
  const cut = fileBoundary(text)
  const from = cut(Math.max(0, start - 72), true)
  const until = end - start > previewLimit ? cut(start + previewLimit, false) : end
  const to = until === end ? cut(Math.min(text.length, end + 72), false) : end
  return {
    before: text.slice(from, start), mark: text.slice(start, until), after: text.slice(end, to),
    leading: from > 0, shortened: until < end, trailing: to < text.length,
  }
}
