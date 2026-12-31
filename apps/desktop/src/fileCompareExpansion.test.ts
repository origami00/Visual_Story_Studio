import { describe, expect, it } from 'vitest'
import { planFileAdoption, planFileRewrite } from './fileAdoption'
import { checkedComparison, checkedExpansion, nextDifferenceLimit } from './fileCompareModel'
import { fileCompareSource } from './fileCompareSource'
import { beginReview, keepOriginal, reviewList } from './fileCompareReview'
import { findFileDifferences } from './fileDifferences'
import type { Work } from './native'

function lines(count: number, mark: string) {
  return Array.from({ length: count }, (_, index) => '站点 ' + (index + 1) + '，今晚' + mark + '天。\r\n').join('')
}

function comparison(text: string, other: string, limit?: number) {
  return checkedComparison(findFileDifferences(text, other, limit), text, other, limit)
}

describe('progressively reviewing long manuscripts', () => {
  it('keeps the first 100 independent differences cheap and disallows expansion on a complete review', () => {
    const text = lines(100, '阴'), other = lines(100, '晴')
    const first = comparison(text, other)
    expect(first.ranges).toHaveLength(100)
    expect(nextDifferenceLimit(first)).toBeUndefined()
    expect(() => checkedExpansion(first, first, text, other)).toThrow()
  })

  it('retains the precise checked prefix and exposes the old group as individual changes', () => {
    const text = lines(101, '🌑'), other = lines(101, '🌕')
    const first = comparison(text, other)
    const before = structuredClone(first)
    expect(first.truncated).toBe(true)
    expect(nextDifferenceLimit(first)).toBe(300)
    const more = checkedExpansion(first, findFileDifferences(text, other, 300), text, other)
    expect(more.ranges.slice(0, 99)).toEqual(first.ranges.slice(0, 99))
    expect(more.ranges).toHaveLength(101)
    expect(more.ranges[99].start).toBe(first.ranges[99].start)
    expect(more.ranges[100].otherEnd).toBe(first.ranges[99].otherEnd)
    expect(more.truncated).toBe(false)
    expect(nextDifferenceLimit(more)).toBeUndefined()
    expect(first).toEqual(before)
  })

  it('preserves zero-width cuts and refuses to write to a group until it has been split', () => {
    const text = lines(302, '阴').replace('100，今晚阴', '100，今晚')
    const other = lines(302, '晴').replace('300，今晚晴', '300，今晚')
    const work = {
      id: 'w', documentId: 'd', title: '车站', revision: 2, updatedAt: 1, sectioned: false,
      chapters: [{ id: 'a', title: '班次', text, archived: false, updatedAt: 1 }],
    } satisfies Work
    const source = fileCompareSource(work, ['a'])
    const first = comparison(text, other)
    const second = checkedExpansion(first, findFileDifferences(text, other, 300), text, other)
    const input = { source, reference: { text: other }, ...second }
    expect(planFileAdoption(input, 99).plan).toMatchObject({ removed: '', inserted: '晴' })
    expect(planFileRewrite(input, 299, '雾').plan).toBeUndefined()
    const kept = keepOriginal(input, beginReview(input), planFileAdoption(input, 0).plan!)
    const last = { ...input, ...checkedExpansion(second, findFileDifferences(text, other, 1000), text, other) }
    expect(reviewList(last, kept)).toHaveLength(301)
    expect(planFileAdoption(last, 299).plan).toMatchObject({ removed: '阴', inserted: '' })
    const target = planFileRewrite(last, 300, '多云转晴').plan!
    expect(target.rawStart).toBe(text.indexOf('阴', text.indexOf('301，')))
    const point = { offset: last.ranges[300].otherStart, kept: [...kept.kept.values()], limit: last.limit }
    const next = text.slice(0, target.rawStart) + '多云转晴' + text.slice(target.rawStart + 1)
    const after = { ...last, ...comparison(next, other, point.limit),
      source: fileCompareSource({ ...work, chapters: [{ ...work.chapters[0], text: next }] }, ['a']) }
    expect(beginReview(after, point)).toEqual({ index: 300, kept: kept.kept })
  })

  it('checks the requested limit locally and never trusts a larger limit from the worker', () => {
    const text = lines(101, '阴'), other = lines(101, '晴')
    const over = { ...findFileDifferences(text, other, 300), limit: 300 }
    expect(() => checkedComparison(over, text, other)).toThrow()
    const first = comparison(text, other)
    expect(() => checkedExpansion(first, first, text, other)).toThrow()
    expect(() => checkedExpansion(first, { ...first, truncated: false }, text, other)).toThrow()
    for (const invalid of [0, 1, 99, 200, 301, 1.5, NaN, Infinity, 10001]) {
      expect(() => findFileDifferences(text, other, invalid)).toThrow()
      expect(() => checkedComparison(first, text, other, invalid)).toThrow()
    }
    for (const [limit, expected] of [[100, 300], [300, 1000], [1000, 3000], [3000, 10000], [10000, undefined]]) {
      expect(nextDifferenceLimit({ ...first, limit })).toBe(expected)
    }
  })

  it('rejects a changed prefix even when both complete reconstructions would be valid', () => {
    const text = lines(112, '阴'), other = lines(112, '晴')
    const first = comparison(text, other)
    const { ranges } = findFileDifferences(text, other, 300)
    const merged = { ...ranges[0], end: ranges[1].end, otherEnd: ranges[1].otherEnd }
    const shifted = { ranges: [merged, ...ranges.slice(2)], truncated: false }
    expect(checkedComparison(shifted, text, other, 300).ranges.length).toBe(111)
    expect(() => checkedExpansion(first, shifted, text, other)).toThrow()
  })

  it('rejects an ambiguous insertion shifted past the end of the previous group', () => {
    const text = lines(101, '阴') + '尾尾', other = lines(101, '晴') + '尾尾尾'
    const first = comparison(text, other)
    const data = findFileDifferences(text, other, 300)
    const tail = data.ranges.at(-1)!
    expect(tail.start).toBe(tail.end)
    tail.start++
    tail.end++
    tail.otherStart++
    tail.otherEnd++
    expect(checkedComparison(data, text, other, 300).ranges).toHaveLength(102)
    expect(() => checkedExpansion(first, data, text, other)).toThrow()
  })
})
