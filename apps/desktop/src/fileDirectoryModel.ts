import { reviewSpanLimit } from './adoptionEdit'
import type { FileCompareInputs } from './fileAdoption'
import type { FileReview } from './fileCompareReview'
import { fileSpanLocator } from './fileCompareSource'
import type { fileBoundary } from './fileDifferences'
import type { Work } from './native'

export type DirectoryFilter = 'all' | 'pending' | 'kept'
export const directoryKinds = {
  all: '全部类型', insert: '插入', delete: '删除', replace: '替换',
  space: '仅空白', punctuation: '仅标点', seam: '跨章或章界',
}
export type DirectoryKind = keyof typeof directoryKinds

interface Row {
  index: number
  chapter: string
  chapterId: string
  title: string
  line: number
  note?: '合并段' | '跨章' | '章界' | '长段'
}

export function chapterLabels(work: Work) {
  return new Map(work.chapters.filter(c => !c.archived).map((c, i) =>
    [c.id, '第 ' + (i + 1) + ' 章 · ' + c.title]))
}

// Walk the selected chapters once, in comparison order. Match the reader's
// seam rule: prefer the next nonempty chapter, except at the very end.
// Directory rows carry no document offsets that could become edit targets.
export function directoryRows({ source, ranges, truncated }: FileCompareInputs, work: Work): Row[] {
  const labels = chapterLabels(work)
  const locate = fileSpanLocator(source)
  let previous: string | undefined
  let cursor = 0, line = 1
  return ranges.map(({ start, end, otherStart, otherEnd }, index) => {
    const { part: { chapter, offset }, seam, crossChapter } = locate(start, end)
    if (previous !== chapter.id) {
      previous = chapter.id
      cursor = offset
      line = 1
    }
    while (cursor < start) {
      const code = source.text.charCodeAt(cursor++)
      if (code === 13 || code === 10) line++
      if (code === 13 && cursor < start && source.text.charCodeAt(cursor) === 10) cursor++
    }
    const note = truncated && index === ranges.length - 1 ? '合并段'
      : crossChapter ? '跨章'
      : seam ? '章界'
      : end - start > reviewSpanLimit || otherEnd - otherStart > reviewSpanLimit ? '长段'
      : undefined
    return { index, chapter: labels.get(chapter.id)!, chapterId: chapter.id, title: chapter.title, line, note }
  })
}

// Scope the counters to the chosen chapter and kind, independently of the
// search term. Never slice a different comparison or renumber its ranges.
export function directoryScope({ source, reference, ranges }: FileCompareInputs, rows: Row[],
  kept: Pick<ReadonlySet<number>, 'has'>, chapterId: string, kind: DirectoryKind) {
  const selected = rows.filter(row => {
    if (chapterId && row.chapterId !== chapterId) return false
    if (kind === 'all') return true
    if (row.note === '合并段') return false
    if (kind === 'seam') return row.note === '跨章' || row.note === '章界'
    const { start, end, otherStart, otherEnd } = ranges[row.index]
    if (kind === 'insert') return start === end
    if (kind === 'delete') return otherStart === otherEnd
    if (kind === 'replace') return start < end && otherStart < otherEnd
    // Both sides must be entirely of that kind, including the invisible
    // remainder of a long mark. An empty side contributes no characters.
    const outside = kind === 'space' ? /[^\p{White_Space}\u200b\ufeff]/u : /\P{Punctuation}/u
    return !outside.test(source.text.slice(start, end)) && !outside.test(reference.text.slice(otherStart, otherEnd))
  })
  const done = selected.reduce((count, row) => count + Number(kept.has(row.index)), 0)
  return { rows: selected, counts: { all: selected.length, pending: selected.length - done, kept: done } }
}

export function findRows({ source, reference, ranges }: FileCompareInputs, rows: Row[],
  kept: Pick<ReadonlySet<number>, 'has'>, filter: DirectoryFilter, query: string) {
  const ordinal = /^#\s*(\d+)$/u.exec(query.trim().normalize('NFKC'))
  const number = ordinal ? Number(ordinal[1]) : undefined
  return rows.filter(({ index, title, note }) => {
    if (filter !== 'all' && kept.has(index) !== (filter === 'kept')) return false
    if (number !== undefined) return index + 1 === number
    if (!query || title.includes(query)) return true
    // An unexpanded group also contains unchanged passages.
    if (note === '合并段') return false
    const r = ranges[index]
    return source.text.slice(r.start, r.end).includes(query) ||
      reference.text.slice(r.otherStart, r.otherEnd).includes(query)
  })
}

export function openDifference(review: FileReview, index: number): FileReview {
  return review.kept.has(index) ? { ...review, inspecting: index } : { ...review, index, inspecting: undefined }
}

const symbols: Record<string, string> = {
  '\r\n': 'CRLF', '\r': 'CR', '\n': 'LF', '\t': 'Tab', ' ': '空格', '　': '全角空格',
  '\u00a0': '不换行空格', '\u200b': '零宽空格', '\ufeff': 'BOM',
}

// Compute summaries only for the visible page. Never return a fragment of
// a flag, a combining sequence or a line break to the visual or spoken label.
export function shortMark(text: string, from: number, to: number, cut: ReturnType<typeof fileBoundary>) {
  if (from === to) return '（空）'
  const stop = to - from > 24 ? cut(from + 24, false) : to
  if (stop <= from) return '（超长字符）'
  return text.slice(from, stop).replace(/\r\n|[\r\n\t \u3000\u00a0\u200b\ufeff\p{Bidi_Control}]/gu,
    char => '〔' + (symbols[char] ?? 'U+' + char.codePointAt(0)!.toString(16).toUpperCase()) + '〕') +
    (stop < to ? '…' : '')
}
