import { describe, expect, it } from 'vitest'
import type { FileCompareInputs } from './fileAdoption'
import { directoryRows, directoryScope, findRows, openDifference, shortMark, type DirectoryKind } from './fileDirectoryModel'
import { fileCompareSource } from './fileCompareSource'
import { fileBoundary, findFileDifferences } from './fileDifferences'
import type { Work } from './native'

function book(texts: string[], other: string, order = texts.map((_, i) => i)) {
  const work = {
    id: 'w', documentId: 'd', title: '潮汐', sectioned: true, revision: 1, updatedAt: 1,
    chapters: texts.map((text, i) => ({
      id: 'c' + i, text, title: i === 0 ? '起点' : '海港', archived: false, updatedAt: 1,
    })),
  } satisfies Work
  const source = fileCompareSource(work, order.map(i => 'c' + i))
  const input: FileCompareInputs = { source, reference: { text: other }, ...findFileDifferences(source.text, other) }
  const rows = directoryRows(input, work)
  const search = (query: string, filter: 'all' | 'pending' | 'kept' = 'all') =>
    findRows(input, rows, new Set([0, 2]), filter, query).map(row => row.index)
  return { rows, search, input }
}

describe('read-only difference directory', () => {
  it('numbers lines per chapter, counting CRLF once and starting again across empty chapters', () => {
    const { rows } = book(['首\r\n旧。\r旧。\n旧。\r\n', '', '旧。\n旧。'], '首\r\n新。\r新。\n新。\r\n新。\n新。')
    expect(rows.map(row => row.line)).toEqual([2, 3, 4, 1, 2])
  })

  it('orders namesake and reordered chapters by the comparison, displaying their actual work numbers', () => {
    const { rows, search } = book(['旧书。\r\n', '旧书。\r\n', '旧书。\r\n'], '新书。\r\n'.repeat(3), [2, 0, 1])
    expect(rows.map(item => item.chapter)).toEqual(['第 3 章 · 海港', '第 1 章 · 起点', '第 2 章 · 海港'])
    expect(search('海港')).toEqual([0, 2])
    expect(search('旧', 'pending')).toEqual([1])
    expect(search('新', 'kept')).toEqual([0, 2])
    expect(search('书')).toEqual([]) // unchanged context is not a match
  })

  it('finds an absolute number across filters, even when typed with full-width punctuation', () => {
    const { search } = book(['春。夏。秋。'], '梅。兰。竹。')
    for (const query of ['#2', '＃２', '#002', ' # 2 ']) {
      expect(search(query, 'pending')).toEqual([1])
      expect(search(query, 'kept')).toEqual([])
    }
    for (const query of ['#0', '#4', '#-1', '#NaN', '#9007199254740993']) expect(search(query)).toEqual([])
  })

  it('keeps punctuation and spaces literal and does not treat the grouped tail as one searchable edit', () => {
    const { search } = book(['风.*起。雨 落。'], '风停起。雨　落。')
    expect(search('.*')).toEqual([0])
    expect(search(' ')).toEqual([1])
    expect(search('　')).toEqual([1])
    const long = book(['旧。'.repeat(99) + '甲。乙。'], '新。'.repeat(99) + '丙。丁。')
    expect(long.rows[99].note).toBe('合并段')
    expect(long.search('#100')).toEqual([99])
    expect(long.search('丁')).toEqual([])
  })

  it('identifies cross-chapter changes and ambiguous insertions without inventing a write target', () => {
    const cross = book(['潮声', '', '渐远。'], '潮水退远。')
    expect(cross.rows[0]).toMatchObject({ chapter: '第 1 章 · 起点', note: '跨章' })
    const gap = book(['前。', '', '后。'], '前。中。后。')
    expect(gap.rows[0]).toMatchObject({ chapter: '第 3 章 · 海港', note: '章界' })
    const eof = book(['前。', '', ''], '前。后。')
    expect(eof.rows[0]).toMatchObject({ chapter: '第 3 章 · 海港', note: '章界' })
  })

  it('does not replace the pending position when opening a kept row', () => {
    const kept = new Map([[2, { offset: 8, chapterId: 'c0', original: '秋', suggestion: '竹' }]])
    const review = { index: 1, kept }
    const viewing = openDifference(review, 2)
    expect(viewing).toEqual({ ...review, inspecting: 2 })
    expect(openDifference(viewing, 0)).toEqual({ index: 0, kept })
    expect(review).toEqual({ index: 1, kept })
  })

  it('renders empty spans, line breaks and invisible controls without splitting a grapheme', () => {
    const show = (text: string) => shortMark(text, 0, text.length, fileBoundary(text))
    expect(show('')).toBe('（空）')
    expect(show('\r\n\r\n')).toBe('〔CRLF〕〔CRLF〕')
    expect(show(' \t　\u202e')).toBe('〔空格〕〔Tab〕〔全角空格〕〔U+202E〕')
    const base = '甲'.repeat(23)
    expect(show(base + '👩‍🔧第二行')).toBe(base + '…')
    expect(show('水' + '\u0301'.repeat(200))).toBe('（超长字符）')
  })
})

describe('narrowing the directory without changing the compared chapters', () => {
  const scope = (input: FileCompareInputs, rows: ReturnType<typeof directoryRows>, type: DirectoryKind, chapter = '') =>
    directoryScope(input, rows, new Set([0, 2]), chapter, type)

  it('counts one namesake independently and preserves global ordinals while searching it', () => {
    const { input, rows } = book(['甲。', '乙。丙。', '乙。丙。'], '新。雨。新。雨。西。', [2, 1, 0])
    const narrowed = scope(input, rows, 'all', 'c1')
    expect(narrowed.counts).toEqual({ all: 2, pending: 1, kept: 1 })
    expect(narrowed.rows.map(r => r.index)).toEqual([2, 3])
    expect(findRows(input, narrowed.rows, new Set([0, 2]), 'pending', '雨').map(r => r.index)).toEqual([3])
    expect(findRows(input, narrowed.rows, new Set([0, 2]), 'kept', '#1')).toEqual([])
    expect(scope(input, rows, 'all', 'missing').rows).toEqual([])
    expect(rows).toHaveLength(5)
  })

  it('classifies insertions, deletions and replacements by the original marks on both sides', () => {
    const { input, rows } = book(['风已停。云未散。雨下了。'], '风早已停。云散。雨来了。')
    for (const [type, expected] of [['insert', 0], ['delete', 1], ['replace', 2]] as const) {
      expect(scope(input, rows, type).rows.map(r => r.index)).toEqual([expected])
    }
  })

  it.each([
    ['\r\n', '\n', 'space'], ['', '\t', 'space'], ['　', '', 'space'], ['\u00a0', ' ', 'space'],
    ['\u200b', '\ufeff', 'space'], ['？', '！', 'punctuation'], ['', '……', 'punctuation'],
    ['，', '', 'punctuation'], ['。！', '？', 'punctuation'], ['\t', '！', 'neither'],
    ['月。', '日！', 'neither'], ['+', '!', 'neither'], ['✈️', '。', 'neither'],
  ])('uses the complete raw spans for %j to %j', (a, b, kind) => {
    const { input, rows } = book(['头' + a + '尾'], '头' + b + '尾')
    expect(rows).toHaveLength(1)
    for (const type of ['space', 'punctuation'] as const) {
      expect(scope(input, rows, type).rows.length).toBe(type === kind ? 1 : 0)
    }
  })

  it('does not classify a clipped mark based on its first visible characters', () => {
    const { input, rows } = book(['甲' + '！'.repeat(180) + '末乙'], '甲？乙')
    expect(rows[0].note).toBe('长段')
    expect(scope(input, rows, 'punctuation').rows).toEqual([])
  })

  it('shows boundaries under their starting chapter only, without treating a grouped tail as one edit', () => {
    const gap = book(['前。', '', '后。'], '前。中间。后。')
    const cross = book(['潮声', '', '渐远。'], '潮水退远。')
    expect(scope(gap.input, gap.rows, 'seam', 'c2').rows).toHaveLength(1)
    expect(scope(gap.input, gap.rows, 'insert').rows).toHaveLength(1)
    expect(scope(cross.input, cross.rows, 'seam', 'c0').rows).toHaveLength(1)
    expect(scope(cross.input, cross.rows, 'seam', 'c2').rows).toHaveLength(0)
    const many = book(['旧。'.repeat(120), '旧。'], '新。'.repeat(121))
    expect(scope(many.input, many.rows, 'all').rows).toHaveLength(100)
    expect(scope(many.input, many.rows, 'replace').rows).toHaveLength(99)
    expect(scope(many.input, many.rows, 'seam').rows).toHaveLength(0)
  })
})
