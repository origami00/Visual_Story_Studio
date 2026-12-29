import { expect, it } from 'vitest'
import { verifyReaderLocation } from './readerEdit'
import type { Project, Work } from './native'

const source: Work = {
  id: 'work', documentId: 'a', title: '同名作品', revision: 5, sectioned: true, updatedAt: 1,
  chapters: ['one','two'].map(id => ({id, title:'同名章', text:'𠮷风\r\n再见', archived:false, updatedAt:1})),
}
const other: Work = {...source, documentId: 'b', chapters: [{...source.chapters[0], id: 'three'}]}
const project: Project = {id: 'p', title: '合成项目', path: '/synthetic', works: [source, other], drafts: []}
const current = {projectId: project.id, work: source, chapterId: 'one'}
const target = {chapter: other.chapters[0], start: 4, end: 6}
const verify = (fresh: Project) => verifyReaderLocation(project, fresh, other, target, current)

it('requires exact project, work, document, chapter, revision and raw content on both sides', () => {
  expect(() => verify(structuredClone(project))).not.toThrow()
  const change: ((p: Project) => unknown)[] = [
    p => p.id = 'new',
    p => p.path = 'changed',
    p => p.works.pop(),
    p => p.works.push(other),
    p => p.works[1].documentId = 'a',
    p => p.works[1].id = 'different',
    p => p.works[1].revision++,
    p => p.works[1].chapters[0].id = 'two',
    p => p.works[1].chapters[0].archived = true,
    p => p.works[1].chapters[0].text = '𠮷风\n再见',
    p => p.works[1].chapters[0].text = '𠮷风\r\n再会',
    p => p.works[0].chapters[0].text = '已变化',
    p => p.works[0].revision++,
  ]
  for (const mutate of change) {
    const fresh = structuredClone(project)
    mutate(fresh)
    expect(() => verify(fresh), mutate.toString()).toThrow('阅读内容已变化')
  }
})

it('accepts a matching local save during navigation, but never relocates a changed selection', () => {
  const saved = structuredClone(project)
  saved.works[0].revision++
  const after = {...current, work: saved.works[0]}
  const check = () => verifyReaderLocation(project, saved, source, {...target, chapter:source.chapters[1]}, after)
  expect(check).not.toThrow()
  saved.works[0].chapters[1].text = '同名章换了正文'
  expect(check).toThrow('阅读内容已变化')
})

it('rejects reversed, out-of-range and split surrogate boundaries in the LF editor', () => {
  for (const [start,end] of [[5,4],[0,7],[-1,0],[1,2],[0,1],[2.5,4]]) {
    expect(() => verifyReaderLocation(project, project, other, {...target,start,end}, current)).toThrow('阅读内容已变化')
  }
})
