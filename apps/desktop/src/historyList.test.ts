import { expect, it } from 'vitest'
import type { HistoryEntry } from './historyApi'
import { newestFirst, timelineRows, versionNameError } from './historyList'

const entry = (id: string, kind: HistoryEntry['kind'], createdAt: number, revision = 1): HistoryEntry =>
  ({ id, kind, createdAt, revision, name: '', note: '', chapterTitle: '序章', source: '', chars: 0 })

it('sorts by milliseconds, then revision, without mutating the native response', () => {
  const rows = [entry('a', 'manual', 100), entry('b', 'automatic', 101), entry('c', 'structure', 100, 2)]
  expect(newestFirst(rows).map(row => row.id)).toEqual(['b', 'c', 'a'])
  expect(rows.map(row => row.id)).toEqual(['a', 'b', 'c'])
})

it('combines kind and text filters, including both sides of a restore', () => {
  const rows = [
    { ...entry('a', 'manual', 0), name: '试稿', note: 'Draft A' },
    entry('b', 'pre_restore', 0), entry('c', 'post_restore', 0),
  ]
  expect(timelineRows(rows, 'restore', '序章', new Set()).map(row => row.entry.id)).toEqual(['b', 'c'])
  expect(timelineRows(rows, 'manual', ' dRaFt ', new Set()).map(row => row.entry.id)).toEqual(['a'])
  expect(timelineRows(rows, 'automatic', '试稿', new Set())).toEqual([])
  expect(timelineRows(rows, 'all', '恢复后', new Set()).map(row => row.entry.id)).toEqual(['c'])
})

it('exposes every grouped save on expansion and locates collapsed saves by their metadata', () => {
  const older = { ...entry('old', 'automatic', 1), note: '初稿' }
  const newer = entry('new', 'automatic', 2)
  const head = { ...entry('head', 'automatic', 3), edits: [older, newer] }
  const sorted = newestFirst([head])
  expect(timelineRows(sorted, 'all', '', new Set()).map(row => [row.entry.id, row.count])).toEqual([['head', 2]])
  expect(timelineRows(sorted, 'automatic', '', new Set(['head'])).map(row => row.entry.id)).toEqual(['head', 'new', 'old'])
  expect(timelineRows(sorted, 'all', '初稿', new Set()).map(row => row.entry.id)).toEqual(['old'])
  expect(head.edits.map(row => row.id)).toEqual(['old', 'new'])
})

it('allows astral Unicode characters at both limits and rejects empty names', () => {
  expect(versionNameError('　 ', '')).toBeTruthy()
  expect(versionNameError('　' + '𠮷'.repeat(80), '🎬'.repeat(1000))).toBe('')
  expect(versionNameError('🎬'.repeat(81), '')).toBeTruthy()
  expect(versionNameError('甲', '甲'.repeat(1001))).toBeTruthy()
})

it('filters stars on immutable named versions without conflating equal names', () => {
  const named = { ...entry('a','manual',30), name: '完稿', markNo: 1 }
  const rows = [named, {...named,id:'b',markNo:2}, {...named,id:'c',kind:'automatic' as const}]
  expect(timelineRows(rows,'starred','完稿',new Set()).map(row=>row.entry.id)).toEqual(['a'])
  expect(timelineRows(rows,'manual','',new Set()).map(row=>row.entry.id)).toEqual(['a','b'])
})
