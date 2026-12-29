import { describe, expect, it } from 'vitest'
import { divide, limitMessage, riskLabel, searchRisks, splitError, type Risks } from './longReview'
import { chapterLimit, partition, planChapters, type Part } from './split'

const part = (key: number, text: string, title='夜航'): Part =>
  ({key,text,title,line:1,empty:false,overlong:false})
const risks = (...indices:number[]): Risks => indices.map(index => ({index,risk:'over'}))
const wide = '𠮷'.repeat(100)

describe('长章拆分只在本次预览中生效', () => {
  it('保持同名章和作者自己的改名，续章可单独改名且不能互串', () => {
    const input = [part(-2,'题记'),part(17,'风\r\n雨\r雪'),part(30,'东西'),part(66,'南北')]
    const edits = new Map([[17,'  夜色  ']])
    const sections = divide(input,edits,risks(1,3),[[3,5],[1]])
    const extra = [...sections.continuations.keys()]
    expect(extra).toHaveLength(3)
    expect(extra.every(k => k < -2)).toBe(true)
    expect(sections.parts.map(p => p.key)).toEqual([-2,17,extra[0],extra[1],30,66,extra[2]])
    expect(sections.parts.map(p => p.text)).toEqual(['题记','风\r\n','雨\r','雪','东西','南','北'])
    edits.set(extra[0],'桥下')
    const result = planChapters(sections.parts,edits,true)
    expect(result.chapters?.map(p => p.title)).toEqual(['夜航','夜色','桥下','夜色（续 2）','夜航','夜航','夜航（续）'])
    expect(input[1].text).toBe('风\r\n雨\r雪')
    expect(input[1].title).toBe('夜航')
  })

  it('不截断长标题，原稿和前言的内部编号不与续章冲突', () => {
    const whole = partition('𠮷\r\n日出',[],[],true)
    const edits = new Map([[-1,wide]])
    const result = divide(whole,edits,risks(0),[[4]])
    expect(result.parts.map(p => p.key)).toEqual([-1,-3])
    expect(planChapters(result.parts,edits,true).chapters).toEqual([
      {title:wide,text:'𠮷\r\n'},{title:'第 1 章（续）',text:'日出'},
    ])
  })

  it('损坏、缺失、交叉或截断字符的切点均不能替换预览', () => {
    const raw = [part(-1,'a𠮷\r\n北岸')]
    for (const cut of [[],[[]],[[0]],[[2]],[[4]],[[5,5]],[[5,3]],[[7]],[[300]],[[NaN]],[[0.5]],[[3],[5]]]) {
      expect(() => divide(raw,new Map(),risks(0),cut)).toThrow(splitError)
    }
    expect(raw[0].text).toBe('a𠮷\r\n北岸')
    for (const [glyph,at] of [['e\u0301',1],['👩🏽‍💻',2],['🇨🇳',2],['☀️',1]] as const) {
      expect(() => divide([part(-1,'海'+glyph+'岸')],new Map(),risks(0),[[1+at]])).toThrow(splitError)
    }
  })

  it('超过整稿的章数限制或拆分后仍有超大记录时整份退回', () => {
    const many = Array.from({length:chapterLimit - 1},(_,i) => part(i,'abc'))
    expect(() => divide(many,new Map(),risks(0),[[1,2]])).toThrow(limitMessage)
    const single = [part(-1,'"'.repeat(4*1024*1024))]
    expect(() => divide(single,new Map(),risks(0),[[1]])).toThrow(splitError)
    expect(searchRisks([part(-2,'序言'),...single])).toEqual(risks(1))
  })

  it('只标记实际有风险的章序，预留区使用可能跳过的提示', () => {
    const input = [part(0,'甲'),part(1,'舟'.repeat(2796000)),part(2,'乙')]
    expect(searchRisks(input)).toEqual([{index:1,risk:'near'}])
    expect(riskLabel(searchRisks(input))).toMatch(/第 2 章.*可能跳过/)
    expect(riskLabel(risks(0,2))).toMatch(/第 1、3 章.*会跳过/)
  })

  it('空白续章不含标题，只在原章保留了标题行时才标为仅标题', () => {
    const source = '\n第一章\r\n\t\t\t\t'
    const before = partition(source,[{start:1,after:6,line:2,title:'第一章'}],[],true)
    const {parts} = divide(before,new Map(),risks(0),[[8]])
    const plan = planChapters(parts,new Map(),true)
    expect(plan.rows.map(r => [r.empty,r.onlyTitle])).toEqual([[true,true],[true,false]])
    expect(plan.onlyTitles).toBe(1)
    expect(plan.chapters?.map(c => c.text).join('')).toBe(source)
  })
})
