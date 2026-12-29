import { expect, it } from 'vitest'
import { lineCount, locateLine } from './lineLocation'
import { editorText } from './lineEndings'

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
