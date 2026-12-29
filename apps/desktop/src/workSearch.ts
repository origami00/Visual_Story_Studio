import type { ReplaceTarget, Work } from './native'
import { editorText } from './lineEndings'
import { isSelected, readSelection, type WorkSelection } from './workSearchSelection'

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
  chapterNumber: number
  /** One-based position among non-overlapping hits in this chapter. */
  ordinal: number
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
export type WorkReplacementTarget = Omit<ReplaceTarget, 'sha256'>
export interface WorkSearchPageOptions {
  offset?: number
  limit?: number
  context?: number
  /** Request only the proposed edits, preserving original chapter ordinals. */
  targets?: readonly WorkReplacementTarget[]
}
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
  return summarize(snapshot).count
}

type ChapterStart = {chapterIndex: number; offset: number}
type Match = Pick<WorkSearchHit, 'ordinal' | 'rawStart' | 'rawEnd' | 'start' | 'end' | 'line' | 'column'> & {chapterIndex: number}

function summarize(snapshot: WorkSearchSnapshot) {
  const chapters: WorkSearchCount['chapters'] = []
  const starts: ChapterStart[] = []
  let total = 0
  let lastChapter = -1
  for (const {chapterIndex} of matches(snapshot)) {
    if (lastChapter !== chapterIndex) {
      starts.push({chapterIndex, offset: total})
      lastChapter = chapterIndex
    }
    const chapterId = snapshot.chapters[chapterIndex].id
    const previous = chapters[chapters.length - 1]
    if (previous?.chapterId === chapterId) previous.count++
    else chapters.push({chapterId, count: 1})
    total++
  }
  return {count: {total, chapters}, starts}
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

/** Streaming KMP: no normalized novel or full hit array. */
function* matches(snapshot: WorkSearchSnapshot, firstChapter = 0, selection?: WorkSelection): Generator<Match> {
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
  for (let chapterIndex = firstChapter; chapterIndex < snapshot.chapters.length; chapterIndex++) {
    const id = snapshot.chapters[chapterIndex].id
    if (selection && !selection.has(id)) continue
    const text = snapshot.chapters[chapterIndex].text
    let matched = 0, dom = 0, line = 1, column = 1, ordinal = 0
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
        // Same non-overlapping semantics as the existing chapter FindBar.
        matched = 0
        ordinal++
        if (selection && !isSelected(selection, id, ordinal)) continue
        yield {chapterIndex, ordinal, rawStart, rawEnd: raw, start: dom - q.length, end: dom,
          line: lines[first], column: columns[first]}
      } else matched = prefix[matched - 1]
    }
  }
}

export function searchWorkPage(snapshot: WorkSearchSnapshot, options: WorkSearchPageOptions = {}): WorkSearchPage {
  return page(snapshot, options)
}

function startForOffset(starts: readonly ChapterStart[], offset: number): ChapterStart {
  let left = 0
  let right = starts.length
  while (left < right) {
    const mid = left + Math.floor((right - left) / 2)
    if (starts[mid].offset <= offset) left = mid + 1
    else right = mid
  }
  return starts[left - 1] ?? {chapterIndex: 0, offset: 0}
}

function page(snapshot: WorkSearchSnapshot, options: WorkSearchPageOptions, summary?: ReturnType<typeof summarize>): WorkSearchPage {
  const offset = integer(options.offset, 0, Number.MAX_SAFE_INTEGER)
  const limit = integer(options.limit, 100, 1000)
  const context = integer(options.context, 40, 200)
  if (!limit) throw new Error('每页至少显示一条结果。')
  const hits: WorkSearchHit[] = []
  let selection: WorkSelection | undefined
  if (options.targets !== undefined) {
    const full = summary ?? summarize(snapshot)
    selection = readSelection(full.count, options.targets)
    const starts: ChapterStart[] = []
    let total = 0, target = 0
    for (const {chapterIndex} of full.starts) {
      if (!selection.has(snapshot.chapters[chapterIndex].id)) continue
      starts.push({chapterIndex, offset: total})
      total += options.targets[target++].count
    }
    if (offset >= total) return {hits, offset, nextOffset: null}
    const start = startForOffset(starts, offset)
    return readPage(snapshot, start, offset, limit, context, selection)
  }
  if (summary && offset >= summary.count.total) return {hits, offset, nextOffset: null}
  return readPage(snapshot, startForOffset(summary?.starts ?? [], offset), offset, limit, context)
}

function readPage(snapshot: WorkSearchSnapshot, start: ChapterStart, offset: number,
  limit: number, context: number, selection?: WorkSelection): WorkSearchPage {
  const hits: WorkSearchHit[] = []
  let index = start.offset
  for (const occurrence of matches(snapshot, start.chapterIndex, selection)) {
    if (index++ < offset) continue
    if (hits.length === limit) return {hits, offset, nextOffset: offset + hits.length}
    const {chapterIndex, ...hit} = occurrence
    const {id, title, text} = snapshot.chapters[chapterIndex]
    hits.push({
      ...hit, chapterId: id, chapterTitle: title, chapterNumber: chapterIndex + 1, match: snapshot.query,
      before: excerpt(text, Math.max(0, hit.rawStart - context), hit.rawStart),
      after: excerpt(text, hit.rawEnd, Math.min(text.length, hit.rawEnd + context)),
    })
  }
  return {hits, offset, nextOffset: null}
}

/** The worker keeps only chapter starts for its current immutable snapshot. */
export function createWorkSearchSession(snapshot: WorkSearchSnapshot) {
  let summary: ReturnType<typeof summarize> | undefined
  return {
    count: () => {
      summary ??= summarize(snapshot)
      return {total: summary.count.total, chapters: summary.count.chapters.map(chapter => ({...chapter}))}
    },
    page: (options: WorkSearchPageOptions = {}) => page(snapshot, options, summary),
  }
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

// Match the LF view with the same non-overlapping scan as the preview. Compare
// raw spans as we go so even a damaged line ending outside the edits is caught.
// Never build a second manuscript or retain a list of every occurrence.
function matchesReplacedChapter(before: string, after: string, spans: Iterable<Match>, replacement: string,
  target: WorkReplacementTarget): boolean {
  const subset = target.selection
  if (!Number.isSafeInteger(target.count) || target.count < 1 || typeof after !== 'string') return false
  if (subset !== undefined && (!subset || !['include', 'exclude'].includes(subset.mode) ||
      !Array.isArray(subset.ordinals) || target.count >= subset.total)) return false
  const ending = before.match(/\r\n?|\n/)?.[0] ?? '\n'
  const insert = replacement.replaceAll('\n', ending)
  let input = 0, output = 0
  function consume(text: string, start: number, end: number) {
    if (start === end) return true
    // Native splices keep a standalone CR and a following LF as two lines.
    if (after[output - 1] === '\r' && text[start] === '\n' && after[output++] !== '\n') return false
    for (let pos = start; pos < end; pos++) {
      if (text.charCodeAt(pos) !== after.charCodeAt(output++)) return false
    }
    return true
  }
  let total = 0, changed = 0, explicit = 0
  for (const {ordinal, rawStart, rawEnd} of spans) {
    total = ordinal
    if (subset) {
      const listed = subset.ordinals[explicit] === ordinal
      if (listed) explicit++
      if (listed !== (subset.mode === 'include')) continue
    }
    if (!consume(before, input, rawStart) || !consume(insert, 0, insert.length)) return false
    input = rawEnd
    changed++
  }
  return changed === target.count && total === (subset?.total ?? target.count) &&
    explicit === (subset?.ordinals.length ?? 0) && consume(before, input, before.length) && output === after.length
}

export function matchesReplacementReceipt(previous: Work, updated: Work, snapshot: WorkSearchSnapshot,
  replacement: string, targets: readonly WorkReplacementTarget[]): boolean {
  if (!targets.length || !snapshot.query || !isWorkSearchCurrent(previous, snapshot) ||
      updated?.id !== previous.id || updated.documentId !== previous.documentId ||
      updated.title !== previous.title || updated.sectioned !== previous.sectioned ||
      !Number.isSafeInteger(updated.revision) || updated.revision !== previous.revision + targets.length ||
      !Array.isArray(updated.chapters) || updated.chapters.length !== previous.chapters.length) return false
  const insert = editorText(replacement)
  if (snapshot.query === insert) return false
  let index = 0
  for (const [i, before] of previous.chapters.entries()) {
    const after = updated.chapters[i]
    if (after?.id !== before.id || after.title !== before.title || after.archived !== before.archived) return false
    const target = targets[index]
    if (target?.chapterId !== before.id) {
      if (after.text !== before.text) return false
      continue
    }
    if (before.archived) return false
    const spans = matches({...snapshot, chapters: [before]})
    if (!matchesReplacedChapter(before.text, after.text, spans, insert, target)) return false
    index++
  }
  return index === targets.length
}
