import { categories, type Action, type Annotation, type AnnotationApi } from './annotationApi'
import { reviewLimit, statusLabel, type ChapterDirectory } from './review'

type Receipt = Awaited<ReturnType<AnnotationApi['change']>>
const invalid = '标记列表与当前文稿不符，请重新读取。'
const mismatch = '未能核对批注回执和当前标记。请重试原操作或重新打开面板核对。'

export function checkedMarks(rows: Annotation[], chapters: ChapterDirectory) {
  if (!Array.isArray(rows) || rows.length > reviewLimit) throw new Error(invalid)
  const ids = new Set<string>()
  for (const row of rows) {
    const chapter = chapters.get(row?.chapterId)?.chapter
    if (!chapter || typeof row.id !== 'string' || !row.id.trim() || ids.has(row.id) ||
        !Number.isSafeInteger(row.version) || row.version < 1 ||
        !Number.isSafeInteger(row.updatedAt) || row.updatedAt < 0 ||
        typeof row.kind !== 'string' || !Object.hasOwn(categories, row.kind) ||
        typeof row.status !== 'string' || !Object.hasOwn(statusLabel, row.status) ||
        typeof row.body !== 'string' || row.body.length > 4096 ||
        typeof row.quote !== 'string' || !row.quote.trim() || row.quote.length > 4096 || row.quote.includes('\r') ||
        (row.start !== null && (!Number.isSafeInteger(row.start) || row.start < 0)) ||
        row.archived !== chapter.archived || typeof row.readOnly !== 'boolean' || (row.archived && !row.readOnly))
      throw new Error(invalid)
    ids.add(row.id)
  }
  return rows
}

function sameFields(a: Annotation, b: Annotation) {
  return a.id === b.id && a.version === b.version && a.kind === b.kind && a.status === b.status &&
    a.body === b.body && a.chapterId === b.chapterId && a.start === b.start && a.quote === b.quote &&
    a.readOnly === b.readOnly && a.archived === b.archived
}

// Native replay deliberately returns the original receipt even when a later
// write has advanced the mark. Read back the same document revision before
// reporting success or moving the author to another item.
export function confirmAnnotation(before: Annotation[], after: Annotation[], action: Action, receipt: Receipt) {
  if (!receipt || typeof receipt.id !== 'string' || !Number.isSafeInteger(receipt.version) ||
      after.length !== before.length + Number(action.op === 'create')) throw new Error(mismatch)
  const byId = new Map(after.map(row => [row.id, row]))
  const saved = byId.get(receipt.id)
  if (!saved || saved.readOnly || saved.archived || saved.version !== receipt.version) throw new Error(mismatch)
  let previous: Annotation | undefined
  for (const row of before) {
    if (row.id === receipt.id) {
      previous = row
      continue
    }
    const current = byId.get(row.id)
    if (!current || !sameFields(current, row) || current.updatedAt !== row.updatedAt) throw new Error(mismatch)
  }
  if (action.op === 'create') {
    if (previous || saved.version !== 1 || saved.status !== 'open' || saved.kind !== action.kind ||
        saved.body !== action.body || saved.chapterId !== action.target.chapterId ||
        saved.start !== action.target.start || saved.quote !== action.target.quote) throw new Error(mismatch)
  } else {
    if (!previous || previous.readOnly || previous.id !== action.id || previous.version !== action.version ||
        saved.version !== previous.version + 1 || saved.updatedAt < previous.updatedAt) throw new Error(mismatch)
    const expected = { ...previous, version: previous.version + 1 }
    if (action.op === 'edit') expected.body = action.body
    if (action.op === 'setStatus') expected.status = action.status
    if (action.op === 'reattach') Object.assign(expected, action.target)
    if (!sameFields(saved, expected)) throw new Error(mismatch)
  }
  return saved
}
