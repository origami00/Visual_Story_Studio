import { describe, expect, it, vi } from 'vitest'
import { checkedComparison, fileExcerpt, resumeDifference } from './fileCompareModel'
import { filePosition } from './fileCompareSource'
import { findFileDifferences } from './fileDifferences'
import { byteLimit, checkedSource } from './manuscriptImport/model'

describe('read-only reference snapshot', () => {
  it.each(['', '  \r\n　', '\ufeff\t'])('allows blank references but still refuses a blank import', text => {
    const data = { text, fileName: '留白.markdown', bytes: text.length * 2 + 2, encoding: 'UTF-16 BE' }
    expect(checkedSource({ ...data, path: 'ignored' }, 'compare')).toEqual({ ...data, format: 'md' })
    expect(() => checkedSource(data)).toThrow('空白')
  })
  it('retains markup and a literal second BOM, rejects invalid names, bodies and lengths', () => {
    const text = '\ufeff# 标题\r一二\n三𠮷\r\n'
    const data = { text, fileName: '来信.md', bytes: text.length * 2 + 2, encoding: 'UTF-16 LE' }
    expect(checkedSource(data, 'compare').text).toBe(text)
    for (const bad of [{ fileName: '.md' }, { fileName: ' .txt' }, { fileName: 'a*.md' },
      { fileName: '稿件/来信.md' }, { text: '\u0000', bytes: 4 }, { text: '\udc00', bytes: 4 },
      { encoding: 'UTF-16' }, { bytes: data.bytes - 2 }, { bytes: byteLimit + 1 }]) {
      expect(() => checkedSource({ ...data, ...bad }, 'compare')).toThrow()
    }
  })
})

const range = (start: number, end: number, otherStart = start, otherEnd = end) =>
  ({ start, end, otherStart, otherEnd })
const result = (...ranges: ReturnType<typeof range>[]) => ({ ranges, truncated: false })

describe('continuing with the same reference', () => {
  const changes = result(range(1, 3, 1, 2), range(8, 9, 7, 7), range(15, 15, 13, 18))
  it('returns to a deletion or an enlarged change at the previous reference position', () => {
    expect(resumeDifference(changes, 7)).toBe(1)
    expect(resumeDifference(changes, 16)).toBe(2)
  })
  it('moves to the next change after correction, wrapping only when necessary', () => {
    expect(resumeDifference(changes, 2)).toBe(1)
    expect(resumeDifference(changes, 11)).toBe(2)
    expect(resumeDifference(changes, 18)).toBe(0)
    expect(resumeDifference(result(), 0)).toBe(0)
  })
  it('finds a trailing deletion folded into the last group by a new change earlier in the text', () => {
    const line = (i: number, word: string) => '渡口第' + i + '号。船员在日志上写下「' + word + '」。雨停了。\r\n'
    const lines = Array.from({ length: 100 }, (_, i) => line(i, '早'))
    const reference = lines.join('') + line(100, '')
    const old = lines.map((row, i) => i ? line(i, '晚') : row).join('') + line(100, '明')
    const before = findFileDifferences(old, reference)
    expect(before.truncated).toBe(false)
    const gap = before.ranges[99]
    expect(gap.otherStart).toBe(gap.otherEnd)
    const edited = old.replace('早', '晚')
    const after = checkedComparison(findFileDifferences(edited, reference), edited, reference)
    expect(after.truncated).toBe(true)
    expect(resumeDifference(after, gap.otherStart)).toBe(99)
    expect(resumeDifference(after, gap.otherStart + 1)).toBe(0)
  })
  it('keeps the external coordinate even if an earlier manual edit shifts the saved manuscript', () => {
    const reference = '前言。𠮷野沿着雨巷回家。\r\n海面有蓝色的光。再见。'
    const before = findFileDifferences(reference.replace('蓝', '红').replace('再', '又'), reference)
    const after = findFileDifferences('后来写了很长的一段序。' + reference.replace('再', '又'), reference)
    const at = resumeDifference(after, before.ranges[0].otherStart)
    expect(after.ranges[at].otherStart).toBe(reference.indexOf('再'))
  })
})

describe('worker reply verification', () => {
  it('rejects false equality, omissions, overlapping spans, adjacent changes and false truncation', () => {
    const first = range(1, 2), second = range(3, 4)
    for (const bad of [null, {}, result(), result(first), result(second), result(second, first),
      result(first, first, second), result(range(1, 2, 1, 1), range(2, 2, 1, 2), second),
      result(range(0, 2), second), result(range(1, 6)), result(range(1.5, 2), second),
      { ranges: [first, second], truncated: true }, { ranges: [null], truncated: false }]) {
      expect(() => checkedComparison(bad, '首甲中乙尾', '首丙中丁尾')).toThrow()
    }
    expect(checkedComparison(result(first, second), '首甲中乙尾', '首丙中丁尾')).toEqual(result(first, second))
    expect(() => checkedComparison(result(range(0, 1, 0, 0), range(2, 2, 1, 2)), '甲甲', '甲甲')).toThrow()
    expect(() => checkedComparison(result(range(2, 5)), '正文abc', '正文xbc')).toThrow()
    expect(() => checkedComparison(result(range(0, 1), range(2, 5)), '正文abc', '别文abx')).toThrow()
  })
  it('rejects a range splitting CRLF, a surrogate pair or a combining sequence on either side', () => {
    for (const [a, b] of [['\r\n', '\r'], ['😄', '😀'], ['e\u0301', 'e\u0300']]) {
      expect(() => checkedComparison(result(range(1, a.length, 1, b.length)), a, b)).toThrow()
      expect(checkedComparison(findFileDifferences(a, b), a, b).ranges).toHaveLength(1)
    }
  })
  it('permits real insertions, deletions and a grouped last change, even without a segmenter', () => {
    for (const supported of [true, false]) {
      if (!supported) vi.stubGlobal('Intl', {})
      try {
        for (const [text, other] of [['', ''], ['\t', ''], ['首旧尾', '首新尾'], ['甲', '甲\r\n'],
          ['🧑🏿‍🚀甲', '🧑‍🚀甲'], ['前后甲'.repeat(103), '前后乙'.repeat(103)]]) {
          const reply = findFileDifferences(text, other)
          expect(checkedComparison(reply, text, other)).toEqual(reply)
        }
      } finally { vi.unstubAllGlobals() }
    }
  })
})

describe('bounded excerpts and raw coordinates', () => {
  it('clips both edges inwards without showing part of a grapheme', () => {
    for (const cluster of ['👩‍🚀', '\r\n', 'e\u0301', '🇨🇳', '𠮷']) {
      const before = '甲'.repeat(71), after = '乙'.repeat(71)
      const at = cluster.length + before.length
      expect(fileExcerpt(cluster + before + '改' + after + cluster, at, at + 1)).toEqual({
        before, mark: '改', after, leading: true, trailing: true, shortened: false,
      })
    }
  })
  it('bounds large replacement previews and never exposes half of a giant first cluster', () => {
    const body = '开'.repeat(143) + '👩‍🚀' + '后'.repeat(600)
    expect(fileExcerpt(body, 0, body.length)).toMatchObject({ mark: '开'.repeat(143), shortened: true })
    const giant = 'e' + '\u0301'.repeat(10000)
    expect(fileExcerpt(giant, 0, giant.length)).toMatchObject({ mark: '', shortened: true })
  })
  it('counts raw lines and Unicode scalar columns consistently on both sides', () => {
    const text = '𠮷\r中\n乙\r\n👩‍🚀e\u0301'
    expect(filePosition(text, text.length)).toEqual({ line: 4, column: 6, folded: 1 })
    expect(filePosition('', 0)).toEqual({ line: 1, column: 1, folded: 0 })
  })
})
