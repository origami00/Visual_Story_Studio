import type { FileComparison } from './fileCompareModel'
import { fileCompareLocation, type FileCompareSource } from './fileCompareSource'
import { fileBoundary, findFileDifferences } from './fileDifferences'
import { sourceError, sourceLimit } from './manuscriptImport/split'
import type { ReaderLocation } from './readerEdit'

export interface FileCompareInputs extends FileComparison {
  source: FileCompareSource
  reference: { text: string }
}

export interface FileAdoption {
  target: ReaderLocation
  rawStart: number
  removed: string
  inserted: string
}

type Decision = { plan: FileAdoption; reason?: never } | { reason: string; plan?: never }
const invalid = '未能核实这处差异，请重新选择对照稿。'
const unsafe = '采纳会拆开或拼接组合字符或换行，请手动修改。'
const encoder = new TextEncoder()

// Only re-segment the adjacent complete graphemes. An edit can join two
// lines into CRLF or pair up flags even when both original cuts were valid.
function safeSplice(text: string, start: number, end: number, inserted: string) {
  const edge = fileBoundary(text)
  if (edge(start, false) !== start || edge(end, false) !== end) return false
  const before = text.slice(start ? edge(start - 1, false) : 0, start)
  const after = text.slice(end, end < text.length ? edge(end + 1, true) : end)
  const joined = fileBoundary(before + inserted + after)
  const from = before.length, to = from + inserted.length
  return joined(from, false) === from && joined(to, false) === to
}

function whole(start: number, end: number, length: number) {
  return Number.isSafeInteger(start) && start >= 0 && Number.isSafeInteger(end) && end >= start && end <= length
}

// The dialog already checked the complete file, encoding, size and worker
// response. Inspect the chosen change without diffing the two books again.
export function planFileAdoption(input: FileCompareInputs, index: number): Decision {
  try {
    const { source, reference, ranges, truncated } = input
    if (!Array.isArray(ranges) || ranges.length > 100 || !Number.isSafeInteger(index) ||
        index < 0 || index >= ranges.length || typeof truncated !== 'boolean' ||
        (truncated && ranges.length !== 100)) return { reason: invalid }
    if (truncated && index === ranges.length - 1) return { reason: '合并段包含多处差异，请手动修改。' }

    const { start, end, otherStart, otherEnd } = ranges[index]
    if (!whole(start, end, source.text.length) || !whole(otherStart, otherEnd, reference.text.length) ||
        !Number.isSafeInteger(source.bytes) || source.bytes < source.text.length || source.bytes > sourceLimit ||
        reference.text.length > sourceLimit) return { reason: invalid }
    if (end - start > 144 || otherEnd - otherStart > 144)
      return { reason: '差异未完整显示，请手动修改。' }

    const removed = source.text.slice(start, end), inserted = reference.text.slice(otherStart, otherEnd)
    if (removed === inserted || sourceError(removed, 'compare') || sourceError(inserted, 'compare') ||
        /\p{Bidi_Control}/u.test(removed + inserted)) return { reason: invalid }
    if (source.bytes - encoder.encode(removed).length + encoder.encode(inserted).length > sourceLimit)
      return { reason: '采纳后所选正文将超过 8 MiB，请缩小选章范围。' }

    const other = fileBoundary(reference.text)
    if (other(otherStart, false) !== otherStart || other(otherEnd, false) !== otherEnd ||
        !safeSplice(source.text, start, end, inserted)) return { reason: unsafe }

    // Refuse a padded span or multiple disjoint changes masquerading as
    // one. The local diff has at most 144 UTF-16 units on either side.
    const local = findFileDifferences(removed, inserted).ranges
    if (local.length !== 1 || local[0].start || local[0].otherStart ||
        local[0].end !== removed.length || local[0].otherEnd !== inserted.length) return { reason: invalid }

    if (start === end && source.parts.some((part, i) => i > 0 && part.offset === start))
      return { reason: '插入点在章节之间，请手动选择要修改的章节。' }
    const { target, crossChapter } = fileCompareLocation(source, start, end)
    if (crossChapter) return { reason: '差异跨章，请逐章手动修改。' }

    const chapter = target.chapter
    const i = source.parts.findIndex(part => part.chapter === chapter)
    const offset = source.parts[i].offset
    const rawStart = start - offset, rawEnd = end - offset
    if (chapter.archived || chapter.id !== source.chapterIds[i] || !whole(rawStart, rawEnd, chapter.text.length) ||
        !source.text.startsWith(chapter.text, offset)) return { reason: invalid }
    if (source.parts.length > 1 && !safeSplice(chapter.text, rawStart, rawEnd, inserted))
      return { reason: unsafe }
    return { plan: { target, rawStart, removed, inserted } }
  } catch {
    return { reason: invalid }
  }
}
