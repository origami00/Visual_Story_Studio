import { chapterTitleError, trimChapterTitle } from '../chapterLabels'
import type { Project, Work } from '../native'

import { sourceError, sourceLimit, chapterLimit, importTitleError, type ImportChapter } from './split'

export type Part = ImportChapter
export type Proposal = { name: string; chapters: Part[] }
export type Request = Proposal & { commandId: string }
export type Format = 'txt' | 'md'
export type Snapshot = {
  format: Format
  text: string
  fileName?: string
  encoding?: 'UTF-8' | 'UTF-8 BOM' | 'UTF-16 LE' | 'UTF-16 BE'
  bytes: number
}
export const byteLimit = sourceLimit
const encoder = new TextEncoder()
const invalid = /[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f\ufffe\uffff\p{Cs}]/u
const printable = /[^\p{White_Space}\ufeff]/u
const id = /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/
const duplicate = '当前项目已有同名作品，请换一个名称。'
const tooLarge = '稿件超过 8 MiB，请分成较小的文件后再导入。'
const noContent = '请至少保留一章有正文的稿件。'
const badText = '稿件含有空字符或无效文字，请核对文件编码或粘贴纯文本。'

// The native picker returns a single read-only snapshot. No path, grant or
// other fields from this reply are forwarded to the write command.
export function checkedSource(input: unknown): Snapshot {
  const fail = '无法核对这份稿件的名称、编码或大小，请重新选择文件。'
  if (!input || typeof input !== 'object') throw Error(fail)
  const { fileName, text, encoding, bytes } = input as Partial<Snapshot>
  if (typeof fileName !== 'string' || /[\\/:\p{Cc}\p{Cs}]/u.test(fileName) ||
      !/\.(?:txt|md|markdown)$/i.test(fileName) || typeof text !== 'string' ||
      typeof bytes !== 'number' || !Number.isSafeInteger(bytes) || bytes < 0 || !encoding ||
      !['UTF-8', 'UTF-8 BOM', 'UTF-16 LE', 'UTF-16 BE'].includes(encoding)) throw Error(fail)
  const error = sourceError(text)
  if (error || bytes > byteLimit) throw Error(error || tooLarge)
  const size = encoding === 'UTF-8' || encoding === 'UTF-8 BOM'
    ? encoder.encode(text).byteLength + (encoding === 'UTF-8 BOM' ? 3 : 0)
    : text.length * 2 + 2
  if (size !== bytes) throw Error(fail)
  return { fileName, text, encoding, bytes, format: /\.txt$/i.test(fileName) ? 'txt' : 'md' }
}

export function workNameError(name: string, works: Work[]) {
  const title = trimChapterTitle(name)
  if (!title) return '请输入作品名称。'
  if (chapterTitleError(name) || invalid.test(title) || !printable.test(title)) return '作品名称须为 1 至 100 个字符，不能包含控制字符。'
  // Match SQLite NOCASE (ASCII letters only), not locale-specific casing.
  const fold = (s: string) => s.replace(/[A-Z]/g, c => c.toLowerCase())
  const key = fold(title)
  return works.some(w => fold(w.title) === key) ? duplicate : ''
}

// A valid manuscript can still exceed the existing per-record search limit
// after JSON escaping. The storage format here is vss.plain_text.v1.
export function oversizedForSearch(parts: Part[]) {
  return parts.some(({text}) => text.length * 3 + 11 > byteLimit &&
    encoder.encode(JSON.stringify({text})).byteLength > byteLimit)
}

export function inspectChapters(chapters: Part[]) {
  let total = 0, empty = 0
  const titles = new Map<string,number>()
  if (!chapters.length || chapters.length > chapterLimit) throw Error('每次可导入 1 至 2,000 章，请调整分章方式。')
  const parts = chapters.map(({ title, text }, i) => {
    const issue = importTitleError(title)
    if (issue) throw Error('第 ' + (i + 1) + ' 章' + issue)
    if (text.length > byteLimit - total) throw Error(tooLarge)
    total += encoder.encode(text).byteLength
    if (total > byteLimit) throw Error(tooLarge)
    if (invalid.test(text)) throw Error(badText)
    if (!printable.test(text)) empty++
    const clean = trimChapterTitle(title)
    titles.set(clean, (titles.get(clean) ?? 0) + 1)
    return { title: clean, text }
  })
  if (empty === chapters.length) throw Error(noContent)
  const repeated = parts.filter(p => titles.get(p.title)! > 1).length
  return { parts, empty, repeated, bytes: total }
}

// The editor receives the entire project. One stale chapter with a current
// revision would otherwise become the base of a later save to another work.
// Compare persisted fields only. Autosave uses client-side display times and
// the list of works may be reordered by the native last-modified sort.
function preserved(before: Work[], after: Work[]) {
  if (after.length !== before.length + 1) return false
  const byDocument = new Map(after.map(w => [w.documentId,w]))
  // Each manuscript is a separate row. Sibling documents may share a work ID.
  if (byDocument.size !== after.length) return false
  return before.every(work => {
    const saved = byDocument.get(work.documentId)
    return saved && saved.id === work.id && saved.revision === work.revision &&
      saved.title === work.title && saved.sectioned === work.sectioned &&
      Array.isArray(saved.chapters) && saved.chapters.length === work.chapters.length && work.chapters.every((chapter,i) => {
        const row = saved.chapters[i]
        return chapter.id === row.id && chapter.title === row.title &&
          chapter.archived === row.archived && chapter.text === row.text
      })
  })
}

// A native refresh always includes both recovery lists and both catalogs.
function readyForEditing(after: Project, receipt: Work) {
  if (!Array.isArray(after.drafts) || after.drafts.length ||
      !Array.isArray(after.creativeDrafts) || after.creativeDrafts.length ||
      !Array.isArray(after.scripts) || !Array.isArray(after.manuscriptDocuments)) return false
  const documents = new Map(after.works.map(w => [w.documentId,w.id]))
  const ids = new Set<string>()
  for (const [entries,kind] of [[after.scripts,'screenplay'],[after.manuscriptDocuments,'novel']] as const) {
    for (const doc of entries) {
      if (doc.kind !== kind || typeof doc.title !== 'string' || !id.test(doc.documentId) ||
          !id.test(doc.workId) || ids.has(doc.documentId)) return false
      if (kind === 'novel' ? documents.get(doc.documentId) !== doc.workId : documents.has(doc.documentId)) return false
      ids.add(doc.documentId)
    }
  }
  return ids.has(receipt.documentId)
}

// A retry can return a work which someone has since revised. Never attach
// the writer to a different text, an existing placement or the wrong project.
export function confirmImport(before: Project, request: Request, receipt: Work, after: Project) {
  const fail = '无法核对新作品的保存结果，原稿仍在本窗口。'
  if (before.id !== after.id || before.title !== after.title || before.path !== after.path ||
      !receipt || !Array.isArray(after.works) || !preserved(before.works,after.works) ||
      !readyForEditing(after,receipt)) throw Error(fail)
  const matches = after.works.filter(item => item.id === receipt.id || item.documentId === receipt.documentId)
  const [work] = matches
  if (matches.length !== 1 || work.id !== receipt.id || work.documentId !== receipt.documentId ||
      work.updatedAt !== receipt.updatedAt || !Number.isSafeInteger(work.updatedAt) || work.updatedAt < 0) throw Error(fail)
  const seen = new Set([before.id])
  for (const item of before.works) {
    seen.add(item.id)
    seen.add(item.documentId)
    for (const row of item.chapters) seen.add(row.id)
  }
  function fresh(value: string) {
    if (typeof value !== 'string' || !id.test(value) || seen.has(value)) throw Error(fail)
    seen.add(value)
  }
  fresh(work.id)
  fresh(work.documentId)
  for (const item of [receipt, work]) {
    if (item.title !== request.name || item.sectioned !== true || item.revision !== 1 ||
        !Array.isArray(item.chapters) || item.chapters.length !== request.chapters.length) throw Error(fail)
  }
  for (const [index, chapter] of work.chapters.entries()) {
    const row = receipt.chapters[index], part = request.chapters[index]
    fresh(chapter.id)
    if (row.id !== chapter.id || row.updatedAt !== chapter.updatedAt || !Number.isSafeInteger(row.updatedAt) || row.updatedAt < 0 ||
        row.archived !== false || chapter.archived !== false || chapter.title !== part.title ||
        row.title !== part.title || chapter.text !== part.text || row.text !== part.text) throw Error(fail)
  }
  return { project: after, documentId: work.documentId, chapterId: work.chapters[0].id }
}

const refusals: Record<string, string> = {
  IMPORT_INVALID_NAME: '请核对作品名称，最多 100 个字符。',
  IMPORT_INVALID_CHAPTER_COUNT: '每次可导入 1 至 2,000 章。',
  IMPORT_INVALID_CHAPTER_TITLE: '请核对每一章的名称，最多 100 个字符。',
  IMPORT_TEXT_TOO_LARGE: tooLarge,
  IMPORT_TEXT_NUL: badText,
  IMPORT_TEXT_INVALID: badText,
  IMPORT_TEXT_EMPTY: noContent,
  [duplicate]: duplicate,
  COMMAND_INVALID: '导入请求无效，请检查作品名和章节。',
  COMMAND_PERMISSION_DENIED: '无法确认写入权限，请核对项目目录。',
  TARGET_NOT_FOUND: '当前项目不可用，请保留稿件并重新打开项目。',
  PROJECT_BUSY: '项目正在使用中，稿件已保留，请稍后再试。',
  MIGRATION_SQL_FAILED: '写入失败，请检查磁盘空间和项目权限后重试。',
}

// Only a first, definite refusal unlocks editing. Once a reply has gone
// missing a later refusal cannot tell us whether the original write landed.
export function refused(error: unknown) {
  const code = error instanceof Error ? error.message : error
  return typeof code === 'string' && Object.hasOwn(refusals, code) ? refusals[code] : undefined
}
