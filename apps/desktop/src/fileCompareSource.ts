import { matchesSavedManuscript } from './exportNavigation'
import { graphemeAt } from './lineLocation'
import type { Chapter, Project, Work } from './native'
import type { ReaderLocation } from './readerEdit'

const limit = 8 * 1024 * 1024
const encoder = new TextEncoder()
const tooLarge = '所选正文超过 8 MiB，请缩小选章范围后再对照。'
const invalid = '无法核对所选章节，请重新选择要对照的正文。'
const stale = '未能核对已保存的文稿和版本，请重新打开项目后再对照。'
const splitGlyph = '差异边界位于组合字符或换行中间，请在本章内手动定位。'

export interface FileCompareSource {
  text: string
  bytes: number
  chapterIds: string[]
  parts: { chapter: Chapter; offset: number }[]
}

function catalog(work: Work) {
  if (!work?.id || typeof work.id !== 'string' || !work.documentId || typeof work.documentId !== 'string' ||
      typeof work.title !== 'string' || typeof work.sectioned !== 'boolean' || !Array.isArray(work.chapters) ||
      !Number.isSafeInteger(work.revision) || work.revision < 1) throw Error(invalid)
  const byId = new Map<string, Chapter>()
  for (const chapter of work.chapters) {
    if (!chapter?.id || typeof chapter.id !== 'string' || byId.has(chapter.id) ||
        typeof chapter.title !== 'string' || typeof chapter.text !== 'string' ||
        typeof chapter.archived !== 'boolean') throw Error(invalid)
    byId.set(chapter.id, chapter)
  }
  return byId
}

// Keep chapter boundaries separate from the joined text. Empty chapters,
// repeated passages and CR / LF on opposite sides of a seam are significant.
export function fileCompareSource(work: Work, chapterIds: string[]): FileCompareSource {
  if (!Array.isArray(chapterIds) || !chapterIds.length) throw Error('请至少选择一章正文进行对照。')
  const byId = catalog(work)
  const parts: FileCompareSource['parts'] = []
  let bytes = 0, offset = 0
  for (const id of chapterIds) {
    const chapter = byId.get(id)
    if (!chapter || chapter.archived) throw Error(invalid)
    byId.delete(id)
    const { text } = chapter
    if (text.length > limit - bytes) throw Error(tooLarge)
    if (/[\ud800-\udfff]/u.test(text)) throw Error(invalid)
    bytes += encoder.encode(text).byteLength
    if (bytes > limit) throw Error(tooLarge)
    parts.push({ chapter: { ...chapter }, offset })
    offset += text.length
  }
  return { text: parts.map(part => part.chapter.text).join(''), bytes, chapterIds: [...chapterIds], parts }
}

export function verifyFileCompare(project: Project, work: Work, currentId: string, fresh: Project): void {
  try {
    const active = catalog(work).get(currentId)
    const bound = project.works.filter(w => w.documentId === work.documentId)
    if (active && !active.archived && bound.length === 1 && bound[0].id === work.id &&
        bound[0].revision === work.revision && !project.drafts?.length && !project.creativeDrafts?.length &&
        matchesSavedManuscript(project, work, fresh)) return
  } catch {
    // A malformed native reply must not disclose manuscript data in an error.
  }
  throw Error(stale)
}

// Check against the *chapter*, not just the joined manuscript. Regional
// indicator pairs can have different boundaries after the chapter break.
function glyphSize(text: string, at: number) {
  if (at === text.length) return 0
  if (text[at] === '\r') return text[at + 1] === '\n' ? 2 : 1
  if (text[at] === '\n') {
    if (text[at - 1] === '\r') throw Error(splitGlyph)
    return 1
  }
  // Both sides of an ordinary letter or ideograph are known boundaries
  // when the neighbors are simple too. Avoid indexing an 8 MiB paragraph.
  if (/^[\x00-\x7f\u3400-\u9fff]+$/.test(text.slice(Math.max(0, at - 1), at + 2))) return 1
  const glyph = graphemeAt(text, at)
  if (!glyph || glyph.index !== at) throw Error(splitGlyph)
  return glyph.segment.length
}

// The directory and kept choices visit sorted offsets. Advance over each
// chapter once, including consecutive empty chapters. The reader uses the
// right side of a seam, but a writing decision requires a single owner.
export function fileSpanLocator({ parts }: FileCompareSource) {
  let i = 0
  return (start: number, end: number) => {
    if (start < parts[i].offset) i = 0
    while (i + 1 < parts.length && parts[i + 1].offset <= start) i++
    const part = parts[i]
    return {
      part, seam: start === end && i > 0 && start === part.offset,
      crossChapter: end > part.offset + part.chapter.text.length,
    }
  }
}

export function fileCompareLocation(source: FileCompareSource, start: number, end: number): {
  target: ReaderLocation; line: number; column: number; crossChapter: boolean
} {
  if (!Number.isSafeInteger(start) || !Number.isSafeInteger(end) ||
      start < 0 || start > end || end > source.text.length) throw Error(invalid)
  // At a seam use the next nonempty chapter. Only EOF belongs to the
  // literal last chapter, even when the selection ends with empty chapters.
  const locate = fileSpanLocator(source)
  const { part, crossChapter } = locate(start, end)
  const last = crossChapter ? locate(end - 1, end).part : part
  const { chapter, offset } = part
  const { text } = chapter
  const from = start - offset
  const width = glyphSize(text, from)
  if (start !== end) glyphSize(last.chapter.text, end - last.offset)
  const to = crossChapter ? from + width : end - offset

  const { line, column, folded } = filePosition(text, from)
  let domEnd = to - folded
  for (let i = from; i < to; i++) {
    if (text.charCodeAt(i) === 13 && text.charCodeAt(i + 1) === 10) { i++; domEnd-- }
  }
  return { target: { chapter, start: from - folded, end: domEnd }, line, column, crossChapter }
}

// Both sides count Unicode scalars. The textarea additionally folds each
// CRLF into one LF, while a lone CR keeps its width.
export function filePosition(text: string, from: number) {
  if (!/[\r\n\udc00-\udfff]/.test(text))
    return { line: 1, column: from + 1, folded: 0 }
  let line = 1, column = 1, folded = 0
  for (let i = 0; i < from; i++) {
    const code = text.charCodeAt(i)
    if (code === 13 || code === 10) {
      line++
      column = 1
      if (code === 13 && text.charCodeAt(i + 1) === 10) { i++; folded++ }
    } else if (code < 0xdc00 || code > 0xdfff) column++
  }
  return { line, column, folded }
}
