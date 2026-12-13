import { expect, it } from 'vitest'
import { destination, validDestination } from './destinations'
import type { Chapter } from '../native'

const chapter: Chapter = {id:'A',title:'同名章',archived:false,text:'潮\r\n🌊回声',updatedAt:1}
const chapterB = {...chapter,id:'B'}
const mark = {chapterId:'A',start:4,quote:'回声',archived:false}

it('按稳定 ID 跳到已核对的中文选区，拒绝同名章、过期正文、已归档章和失效锚点', () => {
  const hit = destination(chapter,mark)!
  expect(hit).toMatchObject({chapterId:'A',start:4,quote:'回声'})
  expect(validDestination('A','海\n🌊回声',hit)).toBe(false)
  expect(validDestination('B','潮\n🌊回声',hit)).toBe(false)
  expect(validDestination('A','潮\n🌊回音',hit)).toBe(false)
  expect(destination(chapterB,mark)).toBeNull()
  expect(destination({...chapter,archived:true},mark)).toBeNull()
  expect(destination(chapter,{...mark,start:null})).toBeNull()
  expect(destination(chapter,{...mark,start:3,quote:'\uDF0A'})).toBeNull()
  expect(destination(chapter,{...mark,quote:''})).toBeNull()
})
