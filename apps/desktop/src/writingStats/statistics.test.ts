import { expect, it } from 'vitest'
import type { Chapter, Work } from '../native'
import { summarize } from './statistics'

function chapter(id:string, text:string, archived=false): Chapter {
  return { id, text, archived, title:'同名',updatedAt:1 }
}
const work: Work = {
  id:'w', documentId:'doc', title:'卷一', sectioned:true, revision:11, updatedAt:1,
  chapters:[chapter('a','　甲，𠀀A2 !\r\n\n \t\n〇é🌊'),chapter('old','归档的文字',true),chapter('b','乙乙')],
}

it('counts Unicode letters and numbers, Han and writer characters separately without merging namesakes', () => {
  const stats = summarize(work,'a')
  expect(stats.current).toEqual({net:6,characters:9,han:3,paragraphs:2})
  expect(stats.total).toEqual({net:8,characters:11,han:5,paragraphs:3})
  expect(stats.chapters.map(row=>row.id)).toEqual(['a','b'])
  expect(summarize(work,'old').current).toBeNull()
  expect(JSON.stringify(stats)).not.toContain('🌊')
})


it('shows live counts for edited text and excludes punctuation from net without changing work data', () => {
  const draft = {...work,chapters:[chapter('a','清风…… 3\t!\n\n　\n✔'),chapter('b',''),chapter('c','\t')]}
  expect(summarize(draft,'a').current).toEqual({net:3,characters:7,han:2,paragraphs:2})
  expect(summarize(draft,'b').current).toEqual({net:0,characters:0,han:0,paragraphs:0})
  expect(summarize({...work,chapters:[]},'a')).toEqual({
    current:null,chapters:[],total:{net:0,characters:0,han:0,paragraphs:0},
  })
  expect(draft.chapters[0].text).toBe('清风…… 3\t!\n\n　\n✔')
})

it('updates a single chapter and an archive in a 1.2 million character manuscript', () => {
  const chapterText='风雨。'.repeat(4000)
  const chapters=Array.from({length:100},(_,i)=>chapter(String(i),chapterText))
  expect(summarize({...work,chapters},'7').total)
    .toEqual({net:800000,characters:1200000,han:800000,paragraphs:100})
  const updated=chapters.slice()
  updated[7]=chapter('7','加笔')
  updated[89]={...updated[89],archived:true}
  const result=summarize({...work,chapters:updated},'7')
  expect(result.current?.net).toBe(2)
  expect(result.total).toEqual({net:784002,characters:1176002,han:784002,paragraphs:99})
  expect(summarize({...work,chapters},'7').total.characters).toBe(1200000)
})
