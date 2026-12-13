import { describe, expect, it } from 'vitest'
import { paragraphs, paragraphAt, captureSelection } from './paragraphs'

describe('正文段落定位', () => {
  it('与正文统计同样跳过空白行，使用 textarea 的 LF 和 UTF-16 选区', () => {
    const list = paragraphs('\r\n　🌊甲 \r\n \r\t乙\r\n')
    expect(list).toEqual([{ start: 1, end: 6 }, { start: 9, end: 11 }])
    expect(paragraphAt(list, 4)).toBe(1)
    expect(paragraphAt(list, 7)).toBe(2)
    expect(paragraphAt(list, 12)).toBe(2)
    expect(paragraphAt([], 0)).toBe(0)
  })
})

it('保留明确选区，空选区取光标所在段落，拒绝切开代理对和无正文', () => {
  const source = '潮汐🌊\r\n　第二段  \n\n'
  expect(captureSelection(source, 2, 7)).toEqual({ start: 2, quote: '🌊\n　第' })
  expect(captureSelection(source, 8, 8)).toEqual({ start: 5, quote: '　第二段  ' })
  expect(() => captureSelection(source, 3, 4)).toThrow()
  expect(() => captureSelection(source, 0, 900)).toThrow()
  expect(() => captureSelection(source, 4, 6)).toThrow()
  expect(() => captureSelection('\r\n　', 1, 1)).toThrow()
})


it('未选中时只引用长段落光标附近的短内容，不截断明确的选择', () => {
  const long = '🌊'.repeat(6400) + '春潮'
  const hit = captureSelection(long, 102, 102)
  expect(hit.quote.length).toBeLessThanOrEqual(96)
  expect(hit.start % 2).toBe(0)
  expect(hit.quote).toBe(long.slice(hit.start, hit.start + hit.quote.length))
  expect(() => captureSelection(long, 0, 5000)).toThrow()
})
