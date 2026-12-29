import { describe, expect, it } from 'vitest'
import {
  chapterPage, partition, planChapters, scanHeadings, sourceError, sourceLimit,
  type SplitMode,
} from './split'

function scan(text: string, mode: SplitMode = 'chinese', level = 0) {
  const result = scanHeadings({text,mode,level})
  if ('error' in result) throw new Error(result.error)
  return result.headings
}

describe('分章预览校正', () => {
  const raw = '  题记𠮷  \r\n\r第一章　渡口\r\n第一章　渡口\n　船。\r尾声'
  const headers = scan(raw)
  const read = (keep = true, ignored: number[] = [], edits = new Map<number,string>()) =>
    planChapters(partition(raw,headers,ignored,keep),edits,keep)

  it('保留前言、同名章、空章以及所有原始换行和空白，提取时只移除标题行及其行结束符', () => {
    const plan = read()
    expect(plan.chapters?.map(c => c.text).join('')).toBe(raw)
    expect(plan.rows.map(c => [c.title,c.line])).toEqual([
      ['序言',1],['第一章　渡口',3],['第一章　渡口',4],['尾声',6],
    ])
    expect([plan.empty,plan.duplicates]).toEqual([2,2])
    expect(read(false).chapters?.map(c => c.text)).toEqual(['  题记𠮷  \r\n\r','','　船。\r',''])
  })

  it('按原始偏移改名和并回正文，未采纳的标题连同换行都回到原稿中', () => {
    const names = new Map([[headers[1].start,'  潮声  ']])
    const old = headers[0].start
    expect(read(false,[old],names).chapters).toEqual([
      {title:'序言',text:'  题记𠮷  \r\n\r第一章　渡口\r\n'},
      {title:'潮声',text:'　船。\r'}, {title:'尾声',text:''},
    ])
    expect(read(true,[],names).chapters?.[2].title).toBe('潮声')
    expect(read(false,headers.map(h => h.start)).chapters).toEqual([{title:'第一章',text:raw}])
  })

  it('没有标题时不改变正文，开头只有空白则不另外创建一章', () => {
    const text = '\n　 \r\n楔子\n　原句\r\n'
    const keep = partition(text,scan(text),[],true)
    expect(keep.map(c => c.text)).toEqual([text])
    expect(partition(text,scan(text),[],false)[0].text).toBe('\n　 \r\n　原句\r\n')
    for (const [source,mode] of [[text,'single'],['第一章的结局不必着急。\r\n  另起一段\n','chinese']] as const) {
      expect(partition(source,scan(source,mode),[],false).map(c => c.text)).toEqual([source])
    }
  })

  it('仅识别独立中文章名，支持全角数字和常用篇章单位', () => {
    const titles = ['前言','序章','第一百零八回 风波','第 ３ 卷：南岸','卷二','第八节','第2篇','番外二','后记']
    expect(scan([...titles,'第五章节奏','引子还没写','他回头看第一章','第3节课。'].join('\r')).map(h => h.title)).toEqual(titles)
  })

  it('只按 ATX 层级切分，围栏关闭符须同类、足够长且独占一行', () => {
    const text = [
      '\ufeff# 书名 ##','  ## C#','````js','## 例子','```','## 仍在代码中',
      '~~~','## 仍是代码','```` 注释','````  ','    ## 缩进代码','##未空格',
      '   ~~~text','## 不分章','~~~~','###### 最后一级','####### 七级','## 尾声',
      '```','## 未闭合前保持原样',
    ].join('\r\n')
    const found = scan(text,'markdown')
    expect(found.map(h => h.title)).toEqual(['书名','C#','最后一级','尾声'])
    expect(scan(text,'markdown',2).map(h => h.title)).toEqual(['C#','尾声'])
    expect(partition(text,found,[],true).map(c => c.text).join('')).toBe(text)
  })

  it('空标题、超长标题、控制字符、组合中的代理项无法越过命名校验', () => {
    const source = '##\n正文\n# ' + '𠮷'.repeat(101)
    const parts = partition(source,scan(source,'markdown'),[],true)
    const names = new Map<number,string>()
    const preview = () => planChapters(parts,names,true)
    expect(preview().chapters).toBeNull()
    names.set(parts[0].key,'夜行')
    expect(preview().invalid).toBe(1)
    for (const name of ['夜\t行','\ufeff　','𠮷'.repeat(101),'　','\ud800','夜\ufffe行','夜\uffff行']) {
      names.set(parts[1].key,name)
      expect(preview().chapters).toBeNull()
    }
    names.set(parts[1].key,'𠮷'.repeat(100))
    expect(preview().chapters?.map(c => c.text).join('')).toBe(source)
  })

  it('超过上限和提取后只剩空白时不能提交，恢复有效分章后可继续', () => {
    const over = '第一章\n正文\n'.repeat(2001)
    const all = scan(over)
    expect(planChapters(partition(over,all,[],true),new Map(),true).chapters).toBeNull()
    const recovered = planChapters(partition(over,all,[all[1].start],true),new Map(),true)
    expect(recovered.chapters).toHaveLength(2000)
    expect(recovered.chapters?.map(c=>c.text).join('')).toBe(over)
    expect(() => scan(over+'尾声')).toThrow('2,000')
    const blank = '第一章\r\n \n第二章\n'
    expect(planChapters(partition(blank,scan(blank),[],false),new Map(),false).chapters).toBeNull()
  })

  it('按 UTF-8 字节限制原稿，拒绝 NUL、未配对代理项和空稿', () => {
    for (const text of ['', '\u0000', '　 \r\n', 'a\udfff']) expect(sourceError(text)).not.toBe('')
    const full = '🌊'.repeat(sourceLimit / 4)
    expect(sourceError(full)).toBe('')
    expect(sourceError(full+' ')).toMatch(/8 MiB/)
    expect(scan(full)).toEqual([])
  })

  it('与文件读取校验一致，控制字符只允许制表符和换行', () => {
    for (let i = 0; i <= 0x9f; i++) {
      const text = '甲' + String.fromCharCode(i) + '乙'
      const allowed = i >= 0x20 && i < 0x7f || [9,10,13].includes(i)
      expect(sourceError(text) === '').toBe(allowed)
    }
    for (const c of ['\ufffe','\uffff','\ud800','\udfff']) expect(sourceError('甲'+c+'乙')).not.toBe('')
    expect(sourceError('甲\r\n\t\r𠮷🌊\u200d乙')).toBe('')
  })

  it('扫描 8 MiB 单行 Markdown，成串尾井号有分隔才移除，原文始终保留', () => {
    const marker = '# 开始 '
    const source = marker + '#'.repeat(sourceLimit - new TextEncoder().encode(marker).length)
    expect(sourceError(source)).toBe('')
    const headings = scan(source,'markdown')
    expect(headings.map(h => h.title)).toEqual(['开始'])
    expect(partition(source,headings,[],true)[0].text).toBe(source)
    expect(scan('# C'+'#'.repeat(1 << 20),'markdown')[0].title).toBeNull()
  })

  it('连续预览页精确还原原值，跨页不拆 UTF-16 代理对或 CRLF', () => {
    const text = '风'.repeat(1599)+'🌊'+'声'.repeat(1598)+'\r\n尾'
    const first = chapterPage(text,0)
    const all = Array.from({length:first.pages},(_,i) => chapterPage(text,i).text)
    expect(all.join('')).toBe(text)
    expect(all.some(p => /[\p{Cs}]/u.test(p) || p.endsWith('\r'))).toBe(false)
    expect(chapterPage('',99)).toEqual({page:0,pages:1,text:''})
  })
})
