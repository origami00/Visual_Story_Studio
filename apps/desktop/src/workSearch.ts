import type { Work } from './native'
import { editorText } from './lineEndings'

export interface WorkSearchSnapshot {
  readonly workId: string
  readonly documentId: string
  readonly revision: number
  readonly query: string
  readonly chapters: readonly Readonly<{id: string; title: string; text: string}>[]
}
export interface WorkSearchHit {
  chapterId: string
  chapterTitle: string
  /** Half-open UTF-16 offsets in the unchanged stored text. */
  rawStart: number
  rawEnd: number
  /** Half-open UTF-16 offsets in textarea.value (CRLF/CR become LF). */
  start: number
  end: number
  line: number
  column: number
  before: string
  match: string
  after: string
}
export interface WorkSearchPageOptions { offset?: number; limit?: number; context?: number }
export interface WorkSearchPage {
  hits: WorkSearchHit[]
  nextOffset: number | null
  offset: number
}
export interface WorkSearchCount {
  total: number
  chapters: {chapterId: string; count: number}[]
}

export function countWorkSearch(snapshot: WorkSearchSnapshot): WorkSearchCount {
  const chapters: WorkSearchCount['chapters'] = []
  let total = 0
  for (const hit of matches(snapshot, 0)) {
    total++
    const previous = chapters[chapters.length - 1]
    if (previous?.chapterId === hit.chapterId) previous.count++
    else chapters.push({chapterId: hit.chapterId, count: 1})
  }
  return {total, chapters}
}

export function createWorkSearch(work: Work, query: string): WorkSearchSnapshot {
  if (query.length > 4096) throw new Error('查找内容不能超过 4096 个字符。')
  return Object.freeze({
    workId: work.id, documentId: work.documentId, revision: work.revision,
    query: editorText(query),
    chapters: Object.freeze(work.chapters.filter(c => !c.archived).map(c =>
      Object.freeze({id: c.id, title: c.title, text: c.text}))),
  })
}

/** Exact text and order checks intentionally avoid collision-prone content hashes. */
export function isWorkSearchCurrent(work: Work, snapshot: WorkSearchSnapshot): boolean {
  if (work.id !== snapshot.workId || work.documentId !== snapshot.documentId || work.revision !== snapshot.revision) return false
  let i = 0
  for (const c of work.chapters) {
    if (c.archived) continue
    const old = snapshot.chapters[i++]
    if (!old || c.id !== old.id || c.text !== old.text || c.title !== old.title) return false
  }
  return i === snapshot.chapters.length
}

function integer(value: number | undefined, fallback: number, max: number): number {
  if (value === undefined) return fallback
  if (!Number.isSafeInteger(value) || value < 0 || value > max) throw new Error('查找分页参数无效。')
  return value
}
function boundary(text: string, at: number): boolean {
  return !(at > 0 && at < text.length && /[\uD800-\uDBFF]/.test(text[at - 1]) && /[\uDC00-\uDFFF]/.test(text[at]))
}
function excerpt(text: string, start: number, end: number): string {
  if (!boundary(text, start)) start--
  if (!boundary(text, end)) end++
  return editorText(text.slice(start, end))
}

/** Streaming KMP: O(query + page) memory, no normalized novel or full hit array. */
function* matches(snapshot: WorkSearchSnapshot, context: number): Generator<WorkSearchHit> {
  const q = snapshot.query
  if (!q.length) return
  const prefix = new Uint32Array(q.length)
  for (let i = 1, k = 0; i < q.length; i++) {
    while (k && q[i] !== q[k]) k = prefix[k - 1]
    if (q[i] === q[k]) k++
    prefix[i] = k
  }
  const raws = new Float64Array(q.length)
  const lines = new Float64Array(q.length)
  const columns = new Float64Array(q.length)
  for (const chapter of snapshot.chapters) {
    const text = chapter.text
    let matched = 0, dom = 0, line = 1, column = 1
    for (let raw = 0; raw < text.length;) {
      const from = raw
      const char = text[raw] === '\r' ? '\n' : text[raw]
      raw += text[raw] === '\r' && text[raw + 1] === '\n' ? 2 : 1
      const slot = dom % q.length
      raws[slot] = from; lines[slot] = line; columns[slot] = column
      while (matched && char !== q[matched]) matched = prefix[matched - 1]
      if (char === q[matched]) matched++
      dom++
      if (char === '\n') { line++; column = 1 } else column++
      if (matched !== q.length) continue
      const first = (dom - q.length) % q.length
      const rawStart = raws[first]
      if (boundary(text, rawStart) && boundary(text, raw)) {
        yield { chapterId: chapter.id, chapterTitle: chapter.title,
          rawStart, rawEnd: raw, start: dom - q.length, end: dom,
          line: lines[first], column: columns[first],
          before: excerpt(text, Math.max(0, rawStart - context), rawStart),
          match: q, after: excerpt(text, raw, Math.min(text.length, raw + context)) }
        // Same non-overlapping semantics as the existing chapter FindBar.
        matched = 0
      } else matched = prefix[matched - 1]
    }
  }
}

/** Offset is a match ordinal. Later pages rescan, keeping memory independent of novel size. */
export function searchWorkPage(snapshot: WorkSearchSnapshot, options: WorkSearchPageOptions = {}): WorkSearchPage {
  const offset = integer(options.offset, 0, Number.MAX_SAFE_INTEGER)
  const limit = integer(options.limit, 100, 1000)
  const context = integer(options.context, 40, 200)
  if (!limit) throw new Error('每页至少显示一条结果。')
  const hits: WorkSearchHit[] = []
  let index = 0
  for (const hit of matches(snapshot, context)) {
    if (index++ < offset) continue
    if (hits.length === limit) return {hits, offset, nextOffset: offset + hits.length}
    hits.push(hit)
  }
  return {hits, offset, nextOffset: null}
}

function assertCurrent(work: Work, snapshot: WorkSearchSnapshot): void {
  if (!isWorkSearchCurrent(work, snapshot)) throw new Error('正文或章节已变化，请重新查找并预览。')
}

export function resolveSearchHit(work: Work, snapshot: WorkSearchSnapshot, hit: WorkSearchHit): {chapterId: string; start: number; end: number} {
  assertCurrent(work, snapshot)
  // Revalidate coordinates without allocating a normalized chapter or prefix.
  const chapter = snapshot.chapters.find(c => c.id === hit.chapterId)
  if (!chapter || !snapshot.query || !Number.isSafeInteger(hit.rawStart) || !Number.isSafeInteger(hit.rawEnd) || hit.rawStart < 0 || hit.rawEnd > chapter.text.length || hit.rawEnd <= hit.rawStart || hit.rawEnd - hit.rawStart > snapshot.query.length * 2 ||
      (chapter.text[hit.rawStart] === '\n' && chapter.text[hit.rawStart - 1] === '\r') || (chapter.text[hit.rawEnd] === '\n' && chapter.text[hit.rawEnd - 1] === '\r') ||
      editorText(chapter.text.slice(hit.rawStart, hit.rawEnd)) !== snapshot.query) throw new Error('查找位置无效，请重新查找。')
  let start = 0
  for (let raw = 0; raw < hit.rawStart; start++) raw += chapter.text[raw] === '\r' && chapter.text[raw + 1] === '\n' ? 2 : 1
  if (start !== hit.start || hit.end !== start + snapshot.query.length || !boundary(chapter.text, hit.rawStart) || !boundary(chapter.text, hit.rawEnd)) throw new Error('查找位置无效，请重新查找。')
  return {chapterId: chapter.id, start: hit.start, end: hit.end}
}

/** Read-only preview. The caller must create a protected version before any write. */
export function previewWorkReplacement(work: Work, snapshot: WorkSearchSnapshot, replacement: string, options: WorkSearchPageOptions = {}) {
  assertCurrent(work, snapshot)
  if (replacement.length > 100_000) throw new Error('替换内容过长。')
  const page = searchWorkPage(snapshot, options)
  // Shared replacement value avoids allocating repeated large strings per hit.
  return {...page, replacement: editorText(replacement), snapshot}
}
