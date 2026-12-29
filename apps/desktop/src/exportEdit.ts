import type { ExportDifference, ExportPreview, ExportRequest, ReviewPage } from './exportApi'
import { checkedPage, checkedPreview } from './exportProof'
import { graphemeAt } from './lineLocation'
import type { Chapter, Work } from './native'
import type { ReaderLocation } from './readerEdit'

function stale(): never {
  throw Error('无法在当前文稿中核对差异位置，请重新预览后再试。')
}

// A grapheme may begin or end outside the review page. CR and LF are
// grapheme boundaries except for a CRLF, which is one LF in the editor.
function selection(chapter: Chapter, raw: number, folded: number, lineStart: number): ReaderLocation {
  const { text } = chapter
  const start = raw - folded
  if (raw === text.length) return { chapter, start, end: start }
  if (text[raw] === '\r' || text[raw] === '\n') return { chapter, start, end: start + 1 }
  const newline = /[\r\n]/gu
  newline.lastIndex = raw
  const lineEnd = newline.exec(text)?.index ?? text.length
  const glyph = graphemeAt(text.slice(lineStart, lineEnd), raw - lineStart)
  if (!glyph) throw Error('当前环境无法核对组合字符，请在正文中手动定位。')
  const from = lineStart + glyph.index - folded
  return { chapter, start: from, end: from + glyph.segment.length }
}

// Walk the selected bodies once without joining them or constructing an
// offset table. Only the target chapter needs page, line and editor offsets.
function scan(chapter: Chapter, bytes: number, d: ExportDifference, page: ReviewPage) {
  const { text } = chapter
  const target = chapter.id === d.chapterId
  let characters = 0, line = 1, lineStart = 0, column = 1, folded = 0
  let number = 1, size = 0, pageStart = 0, pageEnd = text.length, pageByte = bytes
  let location: ReaderLocation | undefined
  for (let i = 0; i < text.length;) {
    const code = text.codePointAt(i)!
    if (code >= 0xd800 && code <= 0xdfff) stale()
    const pair = code === 13 && text.charCodeAt(i + 1) === 10
    const width = pair ? 2 : code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4
    // Match Rust's char::is_whitespace. Avoid a regular expression per
    // letter or Han character on a long manuscript (last White_Space U+3000).
    if (code < 128 ? code !== 32 && (code < 9 || code > 13)
      : code > 0x3000 || !/\p{White_Space}/u.test(text[i])) characters++
    if (target) {
      if (size >= 2048) {
        if (number === d.page) pageEnd = i
        number++
        if (number === d.page) { pageStart = i; pageByte = bytes }
        size = 0
      }
      if (bytes <= d.byteOffset && d.byteOffset < bytes + width) {
        if (number !== d.page || line !== d.line || column !== d.column || d.kind === 'existingLonger') stale()
        location = selection(chapter, i, folded, lineStart)
      }
      if (code === 10 || code === 13) {
        line++
        lineStart = i + (pair ? 2 : 1)
        column = 1
        if (pair) folded++
      } else column++
      size += pair ? 2 : 1
    }
    bytes += width
    i += pair || code > 0xffff ? 2 : 1
  }
  if (target) {
    if (number !== page.pages || pageByte !== d.pageStartByte || pageEnd - pageStart !== page.text.length ||
        !text.startsWith(page.text, pageStart)) stale()
    if (d.kind === 'existingLonger') {
      if (line !== d.line || column !== d.column || d.byteOffset !== bytes) stale()
      location = selection(chapter, text.length, folded, lineStart)
    }
  }
  return { bytes, characters, location }
}

// Called on explicit edit only, after the export preview's digest check.
// The caller revalidates the live project and saved chapter before navigating.
export function exportEditLocation(work: Work, request: ExportRequest, preview: ExportPreview, page: ReviewPage): ReaderLocation {
  if (request?.assemblySourceHash !== undefined) throw Error('组稿中的章节可能来自不同版本，请回到对应文稿核对。')
  if (!work?.id || !work.documentId || !request?.projectId || request.workId !== work.id || request.documentId !== work.documentId ||
      !Number.isSafeInteger(work.revision) || work.revision < 1 || work.revision !== request.revision ||
      !Array.isArray(work.chapters) || !Array.isArray(request.chapterIds) || request.options?.separation !== 'verbatim') stale()
  checkedPreview(preview, request, true)
  const d = preview.difference
  if (!d || !preview.verbatim) stale()
  checkedPage(page, preview, { index: request.chapterIds.indexOf(d.chapterId), page: d.page })

  const chapters = new Map<string, Chapter>()
  for (const chapter of work.chapters) {
    if (!chapter?.id || chapters.has(chapter.id)) stale()
    chapters.set(chapter.id, chapter)
  }
  let bytes = 0, units = 0, location: ReaderLocation | undefined
  for (const item of preview.items) {
    const chapter = chapters.get(item.chapterId)
    if (!chapter || chapter.archived !== false || chapter.title !== item.title || typeof chapter.text !== 'string') stale()
    chapters.delete(item.chapterId)
    if (units < preview.sample.length &&
        !preview.sample.startsWith(chapter.text.slice(0, preview.sample.length - units), units)) stale()
    units += chapter.text.length
    const current = scan(chapter, bytes, d, page)
    if (current.characters !== item.characters) stale()
    bytes = current.bytes
    if (current.location) location = current.location
  }
  if (!location || bytes !== preview.verbatim.bytes || units < preview.sample.length ||
      preview.truncated !== (units > preview.sample.length)) stale()
  return location
}
