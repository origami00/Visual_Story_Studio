import { expect, it } from 'vitest'
import type { DiffPart, DiffRow } from './historyDiff'
import { paginateHistoryDiff } from './HistoryCompare'

const same = (text: string): DiffPart => ({ text, changed: false })
const changed = (text: string): DiffPart => ({ text, changed: true })

it('aligns inline edits when the other side merged the surrounding shared text', () => {
  const row: DiffRow = {
    kind: 'change',
    left: [changed('删'), same('甲乙'), changed('旧'), same('丙丁')],
    right: [same('甲'), changed('增'), same('乙'), changed('新'), same('丙丁')],
  }
  const { pages, changePages } = paginateHistoryDiff([row])
  expect(changePages).toEqual([0, 0, 0])
  expect(pages[0][0].pieces.map(p => [p.left, p.right, p.change])).toEqual([
    ['删', '', 0], ['甲', '甲', undefined], ['', '增', 1], ['乙', '乙', undefined],
    ['旧', '新', 2], ['丙丁', '丙丁', undefined],
  ])
})

it('locates edits across long pages and preserves CRLF, blank lines and supplementary characters', () => {
  const prefix = '甲'.repeat(4095) + '\r\n' + '乙'.repeat(4094) + '𠮷🌉' + '\r\n\r\n'
  const tail = '空行\r\n'.repeat(2200) + '\r尾'
  const row: DiffRow = {
    kind: 'change',
    left: [same(prefix), changed('删'), same(tail)],
    right: [same(prefix), changed('加'), same(tail)],
  }
  const { pages, changePages } = paginateHistoryDiff([row])
  expect(changePages).toHaveLength(1)
  expect(changePages[0]).toBeGreaterThan(0)
  expect(pages[changePages[0]][0].pieces.find(p => p.change === 0)?.right).toBe('加')
  for (const side of ['left', 'right'] as const) {
    const chunks = pages.map(page => page.flatMap(r => r.pieces.map(p => p[side])).join(''))
    expect(chunks.join('')).toBe(row[side].map(p => p.text).join(''))
    expect(chunks.every(chunk => chunk.length <= 4096)).toBe(true)
    expect(chunks.every(chunk => !/[\uD800-\uDBFF]$/.test(chunk))).toBe(true)
    expect(chunks.slice(1).every((part, i) => !(part.startsWith('\n') && chunks[i].endsWith('\r')))).toBe(true)
  }
})

it('counts one coarse insertion across pages and keeps the opposite column empty', () => {
  const text = '\t字\r\n'.repeat(7000)
  const { pages, changePages } = paginateHistoryDiff([{ kind: 'insert', left: [], right: [changed(text)] }])
  expect(changePages).toEqual([0])
  expect(pages.length).toBeGreaterThan(1)
  const pieces = pages.flatMap(page => page.flatMap(r => r.pieces))
  expect(pieces.every(p => p.change === 0 && p.left === '')).toBe(true)
  expect(pieces.map(p => p.right).join('')).toBe(text)
})

it('bounds the number of mounted runs even in short text with dense edits', () => {
  const rows = Array.from({ length: 250 }, (): DiffRow => ({
    kind: 'change', left: [changed('旧'), same('\n')], right: [changed('新'), same('\n')],
  }))
  const { pages, changePages } = paginateHistoryDiff(rows)
  expect(changePages).toHaveLength(rows.length)
  expect(pages.length).toBeGreaterThan(1)
  expect(pages.every(page => page.flatMap(row => row.pieces).length <= 96)).toBe(true)
  expect(changePages.every((index, change) =>
    pages[index].some(row => row.pieces.some(p => p.change === change)))).toBe(true)
  expect(paginateHistoryDiff([])).toEqual({ pages: [[]], changePages: [] })
})

it('keeps combined and joined glyphs together at normal page seams', () => {
  for (const glyph of ['e\u0301', '🎬', '🚴🏽‍♀️', '🇨🇳', '👩‍👩‍👦']) {
    const prefix = '文'.repeat(4095)
    const text = prefix + glyph + '尾'
    const { pages } = paginateHistoryDiff([{ kind: 'equal', left: [same(text)], right: [same(text)] }])
    const parts = pages.map(page => page.flatMap(row => row.pieces.map(piece => piece.left)).join(''))
    expect(parts).toEqual([prefix, glyph + '尾'])
  }
})
