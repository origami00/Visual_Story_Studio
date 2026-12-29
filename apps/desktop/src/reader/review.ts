import type { Chapter } from '../native'
import { categories, type Action, type Annotation, type Kind, type Status } from './annotationApi'

export interface ReviewFilter {
  scope: 'book' | 'chapter'
  group: 'active' | 'bookmark' | 'note' | 'lost' | 'archived' | 'dismissed'
  status: 'all' | 'open' | 'resolved'
  kind: 'all' | Exclude<Kind, 'bookmark'>
  query: string
}

export const allMarks: ReviewFilter = {
  scope: 'book', group: 'active', status: 'all', kind: 'all', query: '',
}
export const pageSize = 60
export const reviewLimit = 10_000

export function chapterDirectory(chapters: Chapter[]) {
  let visible = 0
  let archived = 0
  return new Map(chapters.map((chapter, index) => [chapter.id, {
    chapter, index, label: (chapter.archived ? '已归档 ' + ++archived : String(++visible)) + ' · ' + chapter.title,
  }]))
}
export type ChapterDirectory = ReturnType<typeof chapterDirectory>

export function changeFilter(filter: ReviewFilter, patch: Partial<ReviewFilter>): ReviewFilter {
  const next = { ...filter, ...patch }
  if (next.group === 'bookmark') next.kind = 'all'
  if (next.group === 'bookmark' || next.group === 'dismissed') next.status = 'all'
  return next
}

// A timestamp can change as soon as a note is edited. The chapter's position,
// the verified LF offset and a stable ID keep neighbouring notes in place.
export function orderedMarks(rows: Annotation[], chapters: ChapterDirectory) {
  return rows.slice().sort((a, b) =>
    Number(a.archived) - Number(b.archived) ||
    chapters.get(a.chapterId)!.index - chapters.get(b.chapterId)!.index ||
    (a.start ?? Number.MAX_SAFE_INTEGER) - (b.start ?? Number.MAX_SAFE_INTEGER) ||
    (a.id < b.id ? -1 : a.id > b.id ? 1 : 0))
}

export function reviewMarks(ordered: Annotation[], chapters: ChapterDirectory, chapterId: string, filter: ReviewFilter) {
  const q = filter.query.trim().toLowerCase()
  const visible: Annotation[] = []
  let open = 0, resolved = 0, total = 0
  for (const row of ordered) {
    if (filter.scope === 'chapter' && row.chapterId !== chapterId) continue
    if ((filter.group === 'dismissed') !== (row.status === 'dismissed')) continue
    if (filter.group === 'bookmark' && row.kind !== 'bookmark') continue
    if (filter.group === 'note' && row.kind === 'bookmark') continue
    if (filter.group === 'lost' && (row.start !== null || row.archived)) continue
    if (filter.group === 'archived' && !row.archived) continue
    if (filter.kind !== 'all' && row.kind !== filter.kind) continue
    if (q && ![row.body, row.quote, chapters.get(row.chapterId)!.label, categories[row.kind]]
      .some(value => value.toLowerCase().includes(q))) continue
    total++
    // The progress denominator belongs to the filtered set of notes, before
    // its status tab is applied. Bookmarks have no resolution action.
    if (row.kind !== 'bookmark') {
      if (row.status === 'open') open++
      if (row.status === 'resolved') resolved++
    }
    if (filter.status === 'all' || (row.kind !== 'bookmark' && row.status === filter.status)) visible.push(row)
  }
  return { visible, total, open, resolved }
}

export function afterReview(action: Action, saved: Annotation, filter: ReviewFilter,
  previousIndex: number, remaining: Annotation[]) {
  if (remaining.some(row => row.id === saved.id)) return { selected: saved.id, filter }
  const browsing = filter.scope === 'book' && filter.status === 'all' && filter.kind === 'all' &&
    !filter.query.trim() && (filter.group === 'active' || filter.group === 'dismissed')
  // Only a status change can remove a row during a review pass. Other rows
  // are verified unchanged, so the successor has inherited the same index.
  if (action.op === 'setStatus' && !browsing) {
    const next = remaining[previousIndex] ?? remaining[0]
    return {
      filter, selected: next?.id ?? '',
      notice: !next ? '当前筛选下已没有标记。' :
        previousIndex >= remaining.length ? '已回到首条。' : '已选中下一条。',
    }
  }
  // A new mark, changed text or reattachment may no longer match a search.
  // Show the actual result and offer to return to the author's filter.
  const group = saved.status === 'dismissed' ? 'dismissed' : 'active'
  const next: ReviewFilter = { ...allMarks, group }
  const previous = action.op === 'setStatus' && browsing ? undefined : filter
  return { selected: saved.id, filter: next, previous, notice: previous && '已显示刚保存的标记。' }
}

export const statusLabel: Record<Status, string> = { open: '未处理', resolved: '已解决', dismissed: '已收起' }
