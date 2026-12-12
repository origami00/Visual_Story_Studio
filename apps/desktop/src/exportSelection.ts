import type { Chapter } from './native'

export function exportChapters(chapters: Chapter[]) {
  return chapters.filter(chapter => !chapter.archived)
    .map(({ id, title }, index) => ({ id, title, number: index + 1 }))
}

export function chapterRange(ids: string[], start: string, end: string): string[] {
  if (!/^\d+$/.test(start) || !/^\d+$/.test(end)) return []
  const first = Number(start)
  const last = Number(end)
  if (first < 1 || last < first || last > ids.length) return []
  return ids.slice(first - 1, last)
}

export function toggleChapter(ids: string[], id: string): string[] {
  return ids.includes(id) ? ids.filter(selected => selected !== id) : [...ids, id]
}

export function moveChapter(ids: string[], id: string, step: -1 | 1): string[] {
  const from = ids.indexOf(id)
  const to = from + step
  if (from < 0 || to < 0 || to >= ids.length) return ids
  const moved = [...ids]
  moved[from] = ids[to]
  moved[to] = id
  return moved
}
