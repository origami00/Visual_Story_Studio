import { validDifferenceCount, type FileComparison } from './fileCompareModel'
import { filePosition, type FileCompareSource } from './fileCompareSource'
import { fileBoundary, findFileDifferences } from './fileDifferences'
import { editorText } from './lineEndings'
import { sourceError, sourceLimit } from './manuscriptImport/split'
import { reviewSpanLimit, type AdoptionEdit } from './adoptionEdit'

export interface FileCompareInputs extends FileComparison {
  source: FileCompareSource
  reference: { text: string }
}

type Decision = { plan: AdoptionEdit; reason?: never } | { reason: string; plan?: never }
const invalid = '未能核实这处差异，请重新选择对照稿。'
const unsafe = '采纳会拆开或拼接组合字符或换行，请手动修改。'
const encoder = new TextEncoder()
const plainText = /^[\t\r\n\x20-\x7e\u4e00-\u9fff]*$/u

function safeCuts(text: string, start: number, end: number, inserted?: string, cached?: ReturnType<typeof fileBoundary>) {
  // A plain letter or ideograph resets flags and other contextual runs.
  // Check its immediate predecessor (including a possible Prepend) and
  // the scalar after the end. Avoid scanning a multi-MiB run of flags.
  const plain = /^[A-Za-z0-9\u4e00-\u9fff]/u
  if (!cached && start < end && plain.test(text[start]) && (inserted === undefined || plain.test(inserted))) {
    const width = (at: number) => (text.codePointAt(at) ?? 0) > 0xffff ? 2 : 1
    const from = Math.max(0, start - width(start - 2))
    text = text.slice(from, end + width(end))
    start -= from
    end -= from
  }
  const edge = cached ?? fileBoundary(text)
  if (edge(start, false) !== start || edge(end, false) !== end) return false
  if (inserted === undefined) return true
  // An edit can join two lines into CRLF or pair flags even when both
  // original cuts were valid. Check the new joins in this chapter too.
  const before = text.slice(start ? edge(start - 1, false) : 0, start)
  const after = text.slice(end, end < text.length ? edge(end + 1, true) : end)
  const joined = fileBoundary(before + inserted + after)
  const from = before.length, to = from + inserted.length
  return joined(from, false) === from && joined(to, false) === to
}

// The reference, both fragments and the owner have already matched. Only
// the surrounding manuscript can have changed. Reuse its boundary indexes
// as the review walks forward, even in long runs of regional indicators.
export function keptChoiceVerifier(source: FileCompareSource) {
  const joined = fileBoundary(source.text)
  type Part = FileCompareSource['parts'][number]
  let last: Part | undefined, chapter = joined
  return (part: Part, start: number, end: number, inserted: string) => {
    if (source.bytes + inserted.length * 3 > sourceLimit &&
        source.bytes - encoder.encode(source.text.slice(start, end)).length + encoder.encode(inserted).length > sourceLimit)
      return false
    if (typeof Intl.Segmenter !== 'function' && !plainText.test(source.text.slice(Math.max(0, start - 1), end + 2)))
      return false
    if (!safeCuts(source.text, start, end, inserted, joined)) return false
    if (source.parts.length === 1) return true
    if (last !== part) {
      last = part
      chapter = fileBoundary(part.chapter.text)
    }
    return safeCuts(part.chapter.text, start - part.offset, end - part.offset, inserted, chapter)
  }
}

function whole(start: number, end: number, length: number) {
  return Number.isSafeInteger(start) && start >= 0 && Number.isSafeInteger(end) && end >= start && end <= length
}

function aligned({ source, reference, ranges }: FileCompareInputs, index: number) {
  const { start, end, otherStart, otherEnd } = ranges[index]
  const prev = ranges[index - 1], next = ranges[index + 1]
  const a = index ? prev.end : 0, b = index ? prev.otherEnd : 0
  const c = index + 1 < ranges.length ? next.start : source.text.length
  const d = index + 1 < ranges.length ? next.otherStart : reference.text.length
  return whole(a, start, source.text.length) && whole(b, otherStart, reference.text.length) &&
    whole(end, c, source.text.length) && whole(otherEnd, d, reference.text.length) &&
    (!prev || a < start) && (!next || end < c) &&
    source.text.slice(a, start) === reference.text.slice(b, otherStart) &&
    source.text.slice(end, c) === reference.text.slice(otherEnd, d)
}

// The dialog already checked the complete file, encoding, size and worker
// response. Inspect the chosen change without diffing the two books again.
export function planFileAdoption(input: FileCompareInputs, index: number): Decision {
  try {
    const { source, reference, ranges, truncated } = input
    if (!Array.isArray(ranges) || !Number.isSafeInteger(index) ||
        index < 0 || index >= ranges.length || typeof truncated !== 'boolean' ||
        !validDifferenceCount(ranges.length, truncated, input.limit)) return { reason: invalid }
    if (truncated && index === ranges.length - 1) return { reason: '合并段包含多处差异，请手动修改。' }

    const { start, end, otherStart, otherEnd } = ranges[index]
    if (!whole(start, end, source.text.length) || !whole(otherStart, otherEnd, reference.text.length) ||
        !Number.isSafeInteger(source.bytes) || source.bytes < source.text.length || source.bytes > sourceLimit ||
        reference.text.length > sourceLimit) return { reason: invalid }
    if (end - start > reviewSpanLimit || otherEnd - otherStart > reviewSpanLimit)
      return { reason: '差异未完整显示，请手动修改。' }

    const removed = source.text.slice(start, end), inserted = reference.text.slice(otherStart, otherEnd)
    if (removed === inserted || !aligned(input, index)) return { reason: invalid }
    if (sourceError(removed, 'compare') || sourceError(inserted, 'compare') ||
        /\p{Bidi_Control}/u.test(removed + inserted)) return { reason: '差异含控制字符或无效文字，请手动修改。' }
    if (source.bytes - encoder.encode(removed).length + encoder.encode(inserted).length > sourceLimit)
      return { reason: '采纳后所选正文将超过 8 MiB，请缩小选章范围。' }

    // Without a segmenter the comparison may conservatively group
    // unchanged text. Only offer plain marks and provable adjacent cuts.
    if (typeof Intl.Segmenter !== 'function') {
      if (!plainText.test(source.text.slice(Math.max(0, start - 1), end + 2)) ||
          !plainText.test(reference.text.slice(Math.max(0, otherStart - 1), otherEnd + 1)))
        return { reason: '当前环境无法核对组合字符，请手动修改。' }
    }
    if (!safeCuts(reference.text, otherStart, otherEnd) ||
        !safeCuts(source.text, start, end, inserted)) return { reason: unsafe }

    // Refuse a padded span or multiple disjoint changes masquerading as
    // one. The local diff has at most 144 UTF-16 units on either side.
    const local = findFileDifferences(removed, inserted).ranges
    if (local.length !== 1 || local[0].start || local[0].otherStart ||
        local[0].end !== removed.length || local[0].otherEnd !== inserted.length) return { reason: invalid }

    // Manual navigation may choose a convenient side at a seam. A write
    // requires exactly one owner, even at a leading or trailing empty part.
    const { parts, chapterIds } = source
    if (parts.length !== chapterIds.length || new Set(chapterIds).size !== parts.length) return { reason: invalid }
    let position = 0, owner: FileCompareSource['parts'][number] | undefined
    for (const [i, part] of parts.entries()) {
      const { chapter, offset } = part
      if (offset !== position || !chapter.id || chapter.id !== chapterIds[i] || chapter.archived !== false ||
          !source.text.startsWith(chapter.text, offset)) return { reason: invalid }
      position += chapter.text.length
      if (offset <= start && end <= position) {
        if (owner) return { reason: '插入点在章节之间，请手动选择要修改的章节。' }
        owner = part
      }
    }
    if (position !== source.text.length) return { reason: invalid }
    if (!owner) return { reason: '差异跨章，请逐章手动修改。' }
    const { chapter, offset } = owner
    const rawStart = start - offset
    if (parts.length > 1 && !safeCuts(chapter.text, rawStart, end - offset, inserted))
      return { reason: unsafe }
    const folded = chapter.text.includes('\r\n') ? filePosition(chapter.text, rawStart).folded : 0
    const target = { chapter, start: rawStart - folded, end: rawStart - folded + editorText(removed).length }
    return { plan: { target, rawStart, removed, inserted } }
  } catch {
    return { reason: invalid }
  }
}

// Only the short draft is examined on each input event. Do not scan the
// selected chapters or change the shape of a composing character here.
export function rewriteIssue(original: string, draft: string) {
  if (!draft) return '请输入改写内容。要删除原文，请回正文修改。'
  if (draft.length > reviewSpanLimit) return '改写内容过长，请缩短或回正文修改。'
  if (draft === original) return '与原文相同。请继续改写，或取消后保留原文。'
  if (sourceError(draft, 'compare') || /\p{Bidi_Control}/u.test(draft))
    return '改写内容含控制字符或无效文字，请检查。'
  if (typeof Intl.Segmenter !== 'function' && !plainText.test(draft))
    return '当前环境无法核对组合字符，请回正文修改。'
}

// Keep the original, fully checked range even when the writer has reused
// part of it. Diffing against the draft would shift repeated words or gaps.
export function planFileRewrite(input: FileCompareInputs, index: number, draft: string): Decision {
  const checked = planFileAdoption(input, index)
  if (!checked.plan) return checked
  const { target, removed, rawStart } = checked.plan
  const issue = rewriteIssue(removed, draft)
  if (issue) return { reason: issue }
  const { source, ranges } = input
  if (source.bytes - encoder.encode(removed).length + encoder.encode(draft).length > sourceLimit)
    return { reason: '改写后所选正文将超过 8 MiB，请缩短或缩小选章范围。' }
  const { start, end } = ranges[index]
  if (!safeCuts(source.text, start, end, draft) ||
      (source.parts.length > 1 && !safeCuts(target.chapter.text, rawStart, rawStart + removed.length, draft)))
    return { reason: '改写会拼接组合字符或换行，请调整开头或结尾。' }
  return { plan: { ...checked.plan, inserted: draft, rewrite: true } }
}
