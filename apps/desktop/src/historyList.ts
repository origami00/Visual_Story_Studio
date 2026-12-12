import type { HistoryEntry } from './historyApi'

export const kindLabels: Record<HistoryEntry['kind'], string> = {
  automatic: '自动保存', manual: '命名版本', structure: '章节变更',
  pre_restore: '恢复前', post_restore: '恢复后',
}

export function sourceLabel(source: string) {
  return source === 'system' ? '系统' : source === 'user' ? '用户' : source
}

export type VersionFilter = 'all' | 'manual' | 'starred' | 'automatic' | 'structure' | 'restore'
export const starred = (entry:HistoryEntry) => entry.kind==='manual' && (entry.markNo ?? 0)%2===1

export function newestFirst(entries: readonly HistoryEntry[]) {
  const compare = (a: HistoryEntry, b: HistoryEntry) => b.createdAt - a.createdAt || b.revision - a.revision
  return [...entries].sort(compare).map(entry =>
    entry.edits?.length ? { ...entry, edits: [...entry.edits].sort(compare) } : entry)
}

function matches(entry: HistoryEntry, filter: VersionFilter, term: string) {
  if (filter === 'starred') {
    if (!starred(entry)) return false
  } else if (filter === 'restore') {
    if (entry.kind !== 'pre_restore' && entry.kind !== 'post_restore') return false
  } else if (filter !== 'all' && entry.kind !== filter) return false
  return !term || [entry.name, entry.note, entry.chapterTitle, kindLabels[entry.kind], sourceLabel(entry.source)]
    .some(value => value.toLocaleLowerCase().includes(term))
}

export type TimelineRow = { entry: HistoryEntry; nested: boolean; count: number; expanded: boolean }

// Each collapsed automatic row is the newest save in its group. Search every save,
// exposing matching children even when their group has not been opened.
export function timelineRows(groups: readonly HistoryEntry[], filter: VersionFilter, query: string, expandedIds: ReadonlySet<string>) {
  const rows: TimelineRow[] = []
  const term = query.trim().toLocaleLowerCase()
  for (const entry of groups) {
    const edits = entry.edits ?? []
    const expanded = expandedIds.has(entry.id)
    if (matches(entry, filter, term)) {
      rows.push({ entry, nested: false, count: term ? 0 : edits.length, expanded })
    }
    if (!term && !expanded) continue
    for (const edit of edits) {
      if (matches(edit, filter, term)) rows.push({ entry: edit, nested: !term, count: 0, expanded: false })
    }
  }
  return rows
}

export function versionNameError(name: string, note: string) {
  if (!name.trim()) return '请输入版本名称。'
  if ([...name.trim()].length > 80) return '版本名称最多 80 个字符。'
  if ([...note].length > 1000) return '备注最多 1000 个字符。'
  return ''
}
