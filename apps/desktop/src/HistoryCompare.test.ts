import { expect, it } from 'vitest'
import { diffText, type DiffPart, type DiffRow } from './historyDiff'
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

it('keeps the two pages paired when a full rewrite has thousands of unmatched lines opposite one paragraph', () => {
  const many = '旧稿的原句，先前的场景。\r\n\r\n'.repeat(3000)
  const one = '潮'.repeat(many.length)
  for (const [left,right] of [[many,one],[one,many]]) {
    const {rows,coarse}=diffText(left,right)
    expect(coarse).toBe(true)
    const {pages}=paginateHistoryDiff(rows)
    expect(pages.length).toBeLessThanOrEqual(Math.ceil(left.length / 4096)+1)
    for(const side of ['left','right'] as const) {
      const pieces=pages.map(page=>page.flatMap(r=>r.pieces.map(p=>p[side])).join(''))
      expect(pieces.every(part=>part.length>0)).toBe(true)
      expect(pieces.join('')).toBe(side==='left'?left:right)
    }
  }
})

function pairedPages(left: string, right: string) {
  const { pages, changePages } = paginateHistoryDiff(diffText(left, right).rows)
  expect(changePages).toEqual([0])
  for (const side of ['left', 'right'] as const) {
    const text = side === 'left' ? left : right
    const chunks = pages.map(page => page.flatMap(row => row.pieces.map(piece => piece[side])).join(''))
    expect(chunks.join('')).toBe(text)
    expect(chunks.every(chunk => chunk.length > 0 && chunk.length <= 4096)).toBe(true)
    const segments = new Intl.Segmenter(undefined, {granularity: 'grapheme'}).segment(text)
    let offset = 0
    for (const chunk of chunks) {
      expect(segments.containing(offset)?.index).toBe(offset)
      offset += chunk.length
    }
  }
  return pages.length
}

it('keeps both sides visible for a complete rewrite of fewer than 32 long lines', () => {
  const lines = ('甲'.repeat(511) + '\n').repeat(31)
  const paragraph = '乙'.repeat(lines.length)
  expect(pairedPages(lines, paragraph)).toBe(4)
  expect(pairedPages(paragraph, lines)).toBe(4)
})

it('reserves text on both sides of a replacement when a CRLF pushes the last page across a seam', () => {
  const lines = '甲'.repeat(4095) + '\r\n' + '甲\n'.repeat(2047) + '尾'
  const paragraph = '乙'.repeat(lines.length)
  expect(pairedPages(lines, paragraph)).toBe(3)
  expect(pairedPages(paragraph, lines)).toBe(3)
})

it('shares a multi-page replacement between unequal drafts without splitting joined glyphs', () => {
  const short = '女👩🏽‍💻'.repeat(1070)
  const long = '乙'.repeat(21000)
  expect(pairedPages(short, long)).toBe(6)
  expect(pairedPages(long, short)).toBe(6)
})

it('reserves a whole glyph for every page when uneven clusters occupy the start or end of a draft', () => {
  const clusters = 'a' + '\u0301'.repeat(1001) + ('b' + '\u0301'.repeat(999)).repeat(4)
  for (const short of ['👩🏽‍💻甲乙丙丁', '甲乙丙丁👩🏽‍💻', '甲乙👩🏽‍💻丙丁', clusters]) {
    const long = '乙'.repeat(20480)
    expect(pairedPages(short, long)).toBe(5)
    expect(pairedPages(long, short)).toBe(5)
  }
  const joined = '乙'.repeat(8191) + '🚴🏽‍♀️' + '乙'.repeat(8186)
  expect(joined.length).toBe(4 * 4096)
  expect(pairedPages('甲乙丙丁👩🏽‍💻', joined)).toBe(5)
  expect(pairedPages(joined, '甲乙丙丁👩🏽‍💻')).toBe(5)
})

it('keeps a single new paragraph break precise even when the surrounding text spans pages', () => {
  const left = '首'.repeat(4300) + '尾'.repeat(9200)
  const right = '首'.repeat(4300) + '\r\n' + '尾'.repeat(9200)
  const result = diffText(left, right)
  expect(result.coarse).toBe(false)
  const { pages, changePages } = paginateHistoryDiff(result.rows)
  expect(changePages).toEqual([1])
  const pieces = pages.flatMap(page => page.flatMap(row => row.pieces))
  expect(pieces.map(piece => piece.left).join('')).toBe(left)
  expect(pieces.map(piece => piece.right).join('')).toBe(right)
  expect(pieces.filter(piece => piece.change !== undefined)).toEqual([{left: '', right: '\r\n', change: 0}])
})

it('does not tear a grapheme longer than the page or a flag chain beyond a fixed context window', () => {
  const joined = 'e'+'\u0301'.repeat(9000)
  const text='甲'+joined+'乙'
  const collect=(s:string)=>paginateHistoryDiff([{kind:'equal',left:[same(s)],right:[same(s)]}])
    .pages.map(page=>page.flatMap(row=>row.pieces.map(piece=>piece.left)).join(''))
  expect(collect(text)).toEqual(['甲',joined,'乙'])
  const flags='🇨🇳'.repeat(2400)
  const chunks=collect('甲'+flags+'乙')
  expect(chunks.join('')).toBe('甲'+flags+'乙')
  expect(chunks.slice(0,-1).every(chunk=>chunk.endsWith('🇨🇳'))).toBe(true)
})
