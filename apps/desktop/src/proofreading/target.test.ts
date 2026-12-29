import { describe, expect, it } from 'vitest'
import type { Chapter, Project, Work } from '../native'
import { scan } from './scan'
import { hitKey, nearest, passageText, preview, verifySource, type Session } from './target'

const article = (id: string, text: string): Chapter => ({id,title:'雾',archived:false,updatedAt:3,text})
const a = article('a','　雾。。，\r\n海航👩‍💻呢。')
const b = article('b','　另一章的【待补】\r\n水，。')
const work: Work = {id:'work',documentId:'doc',sectioned:true,revision:12,updatedAt:4,title:'港',chapters:[a,b]}
const live: Project = {id:'p',works:[work],title:'校样',path:'synthetic'}
const hits = scan(work.chapters).hits

describe('校对回到正文',()=>{
  it('只接纳同一项目、作品、文稿和活跃章序，任一页正文变化都使全章对照失效',()=>{
    expect(verifySource('p',work,structuredClone(live))).toBe(true)
    for(const edit of [
      {id:'other'}, {documentId:'other'}, {revision:13}, {chapters:[a]},
      {chapters:[a,{...b,title:'已改'}]}, {chapters:[a,{...b,text:b.text.replace('\r\n','\n')}]},
      {chapters:[b,a]}, {chapters:[a,{...b,archived:true}]}, {chapters:[a,{...b,id:'c'}]},
    ]) expect(verifySource('p',work,{...live,works:[{...work,...edit}]})).toBe(false)
    expect(verifySource('q',work,live)).toBe(false)
    expect(verifySource('p',work,{...live,works:[work,work]})).toBe(false)
  })
  it('可定位合规空白，拒绝字素内部、归档和越界位置',()=>{
    const edge = {chapterId:'a',start:0,end:1,line:1,column:1}
    const lf = a.text.replace('\r\n','\n')
    expect(passageText(work,edge)).toBe(lf)
    expect(passageText(work,{...edge,end:lf.indexOf('💻')})).toBeUndefined()
    expect(passageText(work,{...edge,end:lf.length+1})).toBeUndefined()
    expect(passageText(work,{...edge,start:-1})).toBeUndefined()
    expect(passageText({...work,chapters:[{...a,archived:true}]},edge)).toBeUndefined()
  })
  it('同一处的待补和重复段按具体疑点续查，改稿后回到最近位置',()=>{
    const order = new Map([['a',1]])
    const list = scan([article('a','【待补】海风起了。\n【待补】海风起了。')]).hits
    expect(list).toHaveLength(3)
    expect(list[1].start).toBe(list[2].start)
    const cursor: Session = {projectId:'p',workId:work.id,documentId:work.documentId,revision:12,
      chapterId:'a',start:list[2].start,key:hitKey(list[2]),skipped:new Set(),scope:''}
    expect(nearest(list,order,12,cursor)).toBe(2)
    expect(nearest(list,order,13,cursor)).toBe(1)
    expect(nearest(list.slice(0,-1),order,12,cursor)).toBe(1)
  })
  it('重新检查时从上次定位处向后查找，按原章序回绕，略过键不碰撞',()=>{
    const order = new Map([['a',1],['b',2]])
    const cursor: Session = {projectId:'p',workId:work.id,documentId:work.documentId,revision:12,
      chapterId:'b',start:0,key:hitKey(hits[1]),skipped:new Set(),scope:''}
    expect(hits).toHaveLength(3)
    expect(new Set(hits.map(hitKey)).size).toBe(3)
    expect(nearest(hits,order,13,cursor)).toBe(1)
    expect(nearest(hits,order,13,{...cursor,start:8})).toBe(2)
    expect(nearest(hits,order,13,{...cursor,start:30})).toBe(0)
    expect(nearest(hits,order,13,{...cursor,chapterId:'gone'})).toBe(0)
  })
  it('预览不切代理对，不展开完整长行，不依赖章节标题',()=>{
    const line = '𠮷'.repeat(9000)+'\u200b'+'𠮷'.repeat(9000)
    const issue = scan([{id:'a',text:line}]).hits[0]
    const snippet = preview(line,issue,13)
    expect(snippet).toEqual({before:'…'+'𠮷'.repeat(6),focus:'⟨零宽空格⟩',after:'𠮷'.repeat(6)+'…'})
  })
})
