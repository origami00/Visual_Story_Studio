import { expect, it, vi } from 'vitest'
import { isCaretBoundary, lineCount, locateLine } from './lineLocation'
import { editorText } from './lineEndings'

it('agrees with grapheme cuts for raw CRLF, ASCII, Han and adjoining complex characters', () => {
  const segmenter = new Intl.Segmenter('zh', { granularity: 'grapheme' })
  for (const text of ['\r\n\r甲a\t乙\n𠮷', 'A\u0301B海\uFE0F岸', '👩‍💻🇨🇳甲䷀乙', '\u0600甲乙一', '甲1️⃣乙']) {
    const cuts = new Set([text.length, ...Array.from(segmenter.segment(text), glyph => glyph.index)])
    for (let at = 0; at <= text.length; at++) expect(isCaretBoundary(text, at)).toBe(cuts.has(at))
  }
  for (const at of [-1, 0.5, NaN, Infinity, 3]) expect(isCaretBoundary('甲乙', at)).toBe(false)
})

it('allows known ASCII and Han cuts without a segmenter while keeping uncertain boundaries closed', async () => {
  vi.resetModules()
  vi.stubGlobal('Intl', Object.create(Intl, { Segmenter: { value: undefined } }))
  try {
    const { isCaretBoundary: cut } = await import('./lineLocation')
    const text = '灯甲三下A\tB㐀潮\r\n岸'
    for (let at = 0; at <= text.length; at++) expect(cut(text, at)).toBe(at !== text.indexOf('\n'))
    for (const pair of ['海\u0301', '𠮷', '甲🇨🇳', '\u0600甲', '海\uFE0F']) expect(cut(pair, 1)).toBe(false)
  } finally {
    vi.unstubAllGlobals()
    vi.resetModules()
  }
})

it('uses logical lines, including a final blank line and an empty manuscript', () => {
  const text = editorText('海\r\n\r🦉𠮷回信\n')
  expect(lineCount('')).toBe(1)
  expect(lineCount(text)).toBe(4)
  expect(locateLine('', '1')).toMatchObject({ offset: 0, before: '', after: '' })
  expect(locateLine(text, '2')).toMatchObject({ offset: 2, before: '', after: '' })
  expect(locateLine(text, ' ３ ： ３ ')).toMatchObject({ offset: 7, before: '🦉𠮷', after: '回信' })
  expect(locateLine(text, '3:5')).toMatchObject({ offset: 9, after: '' })
  expect(locateLine(text, '4')).toMatchObject({ offset: text.length, before: '', after: '' })
})

it('refuses missing, invalid and out-of-range line or column values', () => {
  for (const input of ['', ' ', '1:0', '０:1', '9', '1:3', '2:2', '1:', '1.5', '-1', '0x1', '1:1:1', '9999999999']) {
    expect(locateLine('🌙\n', input).error).toBeTruthy()
  }
})

it('reports adjacent scalar columns instead of placing a caret inside a grapheme', () => {
  for (const glyph of ['e\u0301', '👩‍💻', '👨‍👩‍👧‍👦', '🇨🇳', '👍🏽', '❤️', 'क्‍ष']) {
    const text = '首\n甲' + glyph + '乙\n尾'
    const end = 2 + [...glyph].length
    expect(locateLine(text, '2:2').offset).toBe(3)
    expect(locateLine(text, '2:' + end).offset).toBe(3 + glyph.length)
    for (let i = 3; i < end; i++) {
      const result = locateLine(text, '2:' + i)
      expect(result.offset).toBeUndefined()
      expect(result.error).toContain('第 2 列或第 ' + end + ' 列')
    }
  }
})

it('does not split a cluster at either edge of the preview or render an unbounded cluster', () => {
  const huge = 'e' + '\u0301'.repeat(20000)
  const text = huge + '甲' + huge
  expect(locateLine(text, '1:20002')).toMatchObject({ before: '…', after: '甲…' })
  expect(locateLine(text, '1:3').error).toContain('第 1 列或第 20002 列')
})

it('bounds long line previews and keeps scalar boundaries on both edges', () => {
  const text = '𠮷'.repeat(40) + '雨' + '🌙'.repeat(40000)
  const result = locateLine(text, '1:41')
  expect(result.offset).toBe(80)
  expect(result.before).toBe('…' + '𠮷'.repeat(9))
  expect(result.after).toBe('雨' + '🌙'.repeat(12) + '…')
  expect(locateLine(text, '1:42').before).toBe('…' + '𠮷'.repeat(9) + '雨')
})
