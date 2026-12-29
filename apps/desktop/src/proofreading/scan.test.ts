import { describe, expect, it } from 'vitest'
import { editorText } from '../lineEndings'
import { scan, maxFindings, type Rule } from './scan'

const check = (texts: string[], rule?: Rule) =>
  scan(texts.map((text,i) => ({id: 'c'+i, text})),rule)
const quote = (text: string, hit: {start: number; end: number}) => editorText(text).slice(hit.start, hit.end)

describe('文稿校对', () => {
  it('依据编辑器换行、码点列和 UTF-16 选区精确定位，保留原文字节', () => {
    const text = '𠮷海，。\r\n\r天e\u0301光\u200b\t　\n【待补】月亮'
    const found = check([text])
    expect(found.limited).toBe(false)
    expect(found.hits.map(h => [h.rule,h.line,h.column,quote(text,h)])).toEqual([
      ['punctuation',1,3,'，。'],
      ['invisible',3,5,'\u200b'],
      ['trailing',3,6,'\t　'],
      ['placeholder',4,1,'【待补】'],
    ])
    expect(text).toContain('\r\n\r')
  })
  it('比对连续的非空段，保留上一章出处，略过短句、章内间隔的不同段和标点差异', () => {
    const a='「海水淹没了最后一阶。」'
    const b='　'+a+'  '
    const result=check(['短句\n短句\n'+a+'\r\n', '\n'+b+'\n\n'+a+'\n来了\n'+a+'\n'+a.slice(1)], 'duplicate')
    expect(result.hits.map(h => [h.chapterId,h.line,h.previous?.chapterId,h.previous?.line])).toEqual([
      ['c1',2,'c0',3],['c1',4,'c1',2],
    ])
    expect(result.hits[0].column).toBe(2)
    expect(quote('\n'+b,result.hits[0])).toBe(a)
    expect(check(['𠮷𠮷𠮷\n𠮷𠮷𠮷'],'duplicate').hits).toHaveLength(0)
  })
  it('单章筛选保留跨章重复来源，不显示前章其他疑点，不跨空章连接',()=>{
    const text = '天色沉了下来。'
    const context = {id:'a',text:'风，，转向了。\n'+text,contextOnly:true}
    const next = {id:'c',text}
    const one = scan([context,next])
    expect(one.hits).toHaveLength(1)
    expect(one.hits[0]).toMatchObject({chapterId:'c',rule:'duplicate',previous:{chapterId:'a',line:2}})
    expect(scan([context,{id:'b',text:''},next]).hits).toEqual([])
  })
  it('按章核对成对符号，保留跨段对话与层层嵌套的书名，排除中英文单引号歧义', () => {
    expect(check(['“她说《夜行〈雨〉》。\n“我们走吧。”\n「『谁？』」\nTom\'s “海”。']).hits).toEqual([])
    const a='“门没锁。\n）进来。'
    const b='”【下页'
    const found=check([a,b],'pair')
    expect(found.hits.map(h=>[h.chapterId,quote(h.chapterId==='c0'?a:b,h)])).toEqual([
      ['c0','“'],['c0','）'],['c1','”'],['c1','【'],
    ])
  })
  it('保留排版、语气和表情，识别实字占位、特殊不可见字符与成串标点', () => {
    const a='　　……真的？！“对！！”\n👩‍💻 e\u0301 3.14，路 远。'
    expect(check([a]).hits).toEqual([])
    const b='[TODO] 天晴。。\n【待定】\ufeff海\u00ad里\ufffd\n路  \n   \n'
    expect(check([b]).hits.map(h=>quote(b,h))).toEqual(['[TODO]','。。','【待定】','\ufeff','\u00ad','\ufffd','  ','   '])
    expect(check([b],'trailing').hits.map(h=>h.line)).toEqual([3,4])
  })
  it('明确标记检查不完整，不会把未读后缀判成缺少右括号',() => {
    expect(check(['。。，天\n'.repeat(maxFindings)]).limited).toBe(false)
    const large = check(['《'+'。。，天\n'.repeat(maxFindings+1)+'》'])
    expect(large.limited).toBe(true)
    expect(large.hits).toHaveLength(maxFindings)
    expect(large.hits.every(h=>h.rule==='punctuation')).toBe(true)
    expect(check(['《'.repeat(2000)+'》'.repeat(2000)],'pair')).toMatchObject({limited:true,hits:[]})
  })
})
