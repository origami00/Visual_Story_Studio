import {beforeEach, describe, expect, it, vi} from 'vitest'
import {chapterRisk, safeChapterCuts, splitLongChapter} from './longChapter'

const limit = 8 * 1024 * 1024
const jsonBytes = (text: string) => new TextEncoder().encode(JSON.stringify({text})).length
const safe = limit - 1024 - jsonBytes('')

function check(text: string, count = 2) {
  const parts = splitLongChapter(text)!
  expect(parts).not.toBeNull()
  expect(parts.length).toBe(count)
  // Keep failures bounded even when the test source is several MiB.
  expect(parts.join('') === text).toBe(true)
  for (const part of parts) {
    if (count > 1) expect(part.length).toBeGreaterThan(0)
    expect(/[\p{Cs}]/u.test(part)).toBe(false)
    expect(chapterRisk(part)).toBeNull()
    expect(jsonBytes(part)).toBeLessThanOrEqual(limit-1024)
  }
  return parts
}

describe('导入长章的搜索记录预算', () => {
  it('按真实 UTF-8 JSON 字节和元数据余量判定，两条界线允许相等', () => {
    const sample = '　甲𠮷e\u0301\n\r\t"\\\b\f\u0000\u2028\u2029'
    const exact = (reserve: number) => sample+'a'.repeat(limit-reserve-jsonBytes(sample))
    expect(chapterRisk(exact(1024))).toBeNull()
    expect(chapterRisk(exact(1024)+'a')).toBe('near')
    expect(chapterRisk(exact(419))).toBe('near')
    expect(chapterRisk(exact(419)+'a')).toBe('over')
    expect(chapterRisk('字'.repeat(Math.floor(limit/3)))).toBe('over')
    expect(chapterRisk('\t'.repeat(limit/2))).toBe('over')
    expect(chapterRisk('𠮷'.repeat(limit/4))).toBe('over')
  })

  it('安全章节原样保留，临界章节可在自然段边界拆分，CRLF 保持成对', () => {
    for (const text of ['','\t　\n','题记\r\n𠮷\r','a'.repeat(safe)]) check(text,1)
    const left = '甲'.repeat(1_370_000)+'\r\n'
    const text = left+'b'.repeat(safe-jsonBytes(left)+12)
    expect(chapterRisk(text)).toBe('near')
    expect(check(text)[0].length).toBe(left.length)
  })

  it('单行 8 MiB 按字节均分，有标点优先落在完整引语之后', () => {
    const text = 'a'.repeat(limit)
    expect(check(text)[0].length).toBe(limit/2)
    const left = '甲'.repeat(1_380_000)+'“回航！”'
    const raw = left+'b'.repeat(limit-new TextEncoder().encode(left).length)
    expect(check(raw)[0].length).toBe(left.length)
  })

  it('十万行保持原序，转义密集时为每章分别保留预算', () => {
    const line = '𠮷'+'段落'.repeat(12)+'。\r\n'
    const draft = line.repeat(103_000)
    expect(check(draft)[0].endsWith('\r\n')).toBe(true)
    const escaped = '"\\\r\n'.repeat(limit/4)
    const chapters = check(escaped,3)
    expect(chapters.every(c => c.endsWith('\r\n'))).toBe(true)
    expect(Math.max(...chapters.map(c => c.length))).toBeLessThan(limit*.34)
  })

  it('空白不丢失，可避开纯空白章时选择有内容的边界', () => {
    const blank = ' '.repeat(safe - 2000)
    for (const text of [blank+'x'.repeat(2100),'x'.repeat(2100)+blank]) {
      expect(check(text).every(s => s.trim().length > 0)).toBe(true)
    }
  })
})

describe.each([true,false])('字素边界，Intl.Segmenter 可用性 %s', native => {
  beforeEach(() => {
    if (native) return
    vi.stubGlobal('Intl',Object.create(Intl,{Segmenter:{value:undefined}}))
    return () => { vi.unstubAllGlobals() }
  })

  it('拒绝异常切点列表、逆序、重复、半个换行及字素内部的所有 UTF-16 位置', () => {
    const units = ['甲','𠮷','\r\n','e\u0301','👩🏽‍💻','🇨🇳','🇳🇿','☀️','乙']
    const source = units.join('')
    const valid = units.slice(0,-1).map((_,i) => units.slice(0,i+1).join('').length)
    const accepts = (sites: number[]) => safeChapterCuts(source,sites)
    expect(accepts(valid)).toBe(true)
    for (let i = 0; i <= source.length; i++) expect(accepts([i])).toBe(valid.includes(i))
    for (const sites of [[],[-1],[2.5],[NaN],[Infinity],[source.length+1],[3,1],[1,1],[1,2]])
      expect(accepts(sites)).toBe(false)
    expect(safeChapterCuts('0123456789',[1,2,3,4,5,6,7,8,9])).toBe(false)
    expect(safeChapterCuts('a\r\nb',[2])).toBe(false)
  })

  it('不拆开连续国旗中的任意一对区域指示符', () => {
    const source = '🇨🇳'.repeat(limit/8-1)+'a'
    const parts = splitLongChapter(source)!
    expect(parts.length).toBe(2)
    expect(parts[0].endsWith('🇨🇳')).toBe(true)
    expect(parts[1].startsWith('🇨🇳')).toBe(true)
    expect(safeChapterCuts(source,[parts[0].length])).toBe(true)
    expect(safeChapterCuts(source,[parts[0].length-2])).toBe(false)
    expect(parts.join('') === source).toBe(true)
  })

  it('保护组合符、变体、肤色及 ZWJ 表情', () => {
    for (const glyph of ['e\u0301','👩🏽‍💻','☀️']) {
      const side = '甲'.repeat(Math.floor((limit-jsonBytes(glyph))/6))
      const source = side+glyph+side
      const result = splitLongChapter(source)!
      expect(result.length).toBe(2)
      expect(result.join('') === source).toBe(true)
      expect([side.length,side.length+glyph.length]).toContain(result[0].length)
      expect(result.every(part => chapterRisk(part) === null)).toBe(true)
    }
  })

  it('长字素自己能装进一章，但加上任一边都会超限时分为三章', () => {
    const glyph = 'e'+'\u0301'.repeat((limit-1102)/2)
    const side = '甲'.repeat(180)
    const parts = splitLongChapter(side+glyph+side)!
    expect(parts.map(p => p.length)).toEqual([side.length,glyph.length,side.length])
    expect(parts[1] === glyph).toBe(true)
    expect(parts.every(part => chapterRisk(part) === null)).toBe(true)
  })

  it('一个字素就超出安全预算时退出，不拆开或截掉文字', () => {
    expect(splitLongChapter('e'+'\u0301'.repeat((limit-2)/2)) === null).toBe(true)
    expect(splitLongChapter('👩'+'\u200d👩'.repeat(Math.floor((limit-4)/7))) === null).toBe(true)
  })
})
