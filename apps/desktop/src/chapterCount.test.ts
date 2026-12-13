import {describe,expect,it} from 'vitest'
import {chapterCount,count} from './settings'

function reference(text:string) {
  let characters=0, paragraphs=0, started=false
  for(const scalar of text){
    if(scalar==='\n')started=false
    if(/\s/u.test(scalar))continue
    characters++
    if(!started){paragraphs++;started=true}
  }
  return {characters,paragraphs}
}
describe('immutable chapter statistics',()=>{
  it('matches every previous LF, whitespace and Unicode scalar counting rule',()=>{
    const chunks=['','\r','\n','\r\n','　','\v','\f','\t','\u00a0','\u2028','\u2029','\ufeff','\x00','\u0085','甲','A','🌊','𠀀','\ud83c','\udf0a','e\u0301']
    for(const a of chunks)for(const b of chunks)for(const c of ['','\n','字','\udf0a']){
      const text=a+b+c
      expect(count(text)).toEqual(reference(text))
    }
  })
  it('shares counts for immutable snapshots and keeps a changed chapter independent',()=>{
    const original={text:'界'.repeat(100000)+'🌊'}
    expect(chapterCount(original)).toBe(chapterCount(original))
    expect(chapterCount({...original,text:original.text+'\r\n另'})).toEqual({characters:100002,paragraphs:2})
    expect(chapterCount(original)).toEqual({characters:100001,paragraphs:1})
  })
})
