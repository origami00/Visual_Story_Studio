import { describe, expect, it } from 'vitest'
import type { Project } from '../native'
import type { SearchNavigationTarget } from './navigation'
import { proseLocation } from './locate'
import { prepareLocation } from './prepareLocation'

const chapter = { id: 'a', title: '🌊返潮', text: '同名章节', archived: false, updatedAt: 1 }
const work = { id: 'work', documentId: 'book', title: '作品', sectioned: true, revision: 7, updatedAt: 1,
  chapters: [chapter, { ...chapter, id: 'b' }, { ...chapter, id: 'bin', archived: true }] }
const project: Project = { id: 'p', title: '项目', path: '', works: [work] }
const target: SearchNavigationTarget = {
  projectId: 'p', kind: 'chapter', id: 'section', occurrence: null, revision: 7, sha256: 'hash', uri: 'uri',
  context: { workId: 'work', documentId: 'book', chapterId: 'b', documentRevision: 7 },
  selection: { field: 'title', start: 2, end: 4, text: '返潮' },
}

describe('novel document title search', () => {
  const doc = { documentId: 'book', workId: 'work', kind: 'novel' as const, title: '🌊重写稿' }
  const catalog = { ...project, manuscriptDocuments: [doc, { ...doc, documentId: 'sibling' }] }
  const title: SearchNavigationTarget = {
    ...target, kind: 'document', id: 'book',
    context: { workId: 'work', documentId: 'book', documentRevision: 7 },
    selection: { field: 'title', start: 2, end: 5, text: '重写稿' },
  }
  it('retains the requested document without forcing a chapter or using a work title', async () => {
    const location = await prepareLocation(catalog, title, 'sibling')
    expect(location.documentId).toBe('book')
    expect(location.chapterId).toBeUndefined()
    expect(location.target.selection?.text).toBe('重写稿')
    expect(proseLocation(project, { ...title, selection: null }).work).toBe(work)
  })
  it('requires a single catalog match, exact revision, field, text and work binding', () => {
    for (const docs of [undefined, [], [doc, doc], [{ ...doc, title: work.title }],
      [{ ...doc, workId: 'other' }], [{ ...doc, documentId: 'sibling' }]])
      expect(() => proseLocation({ ...project, manuscriptDocuments: docs }, title)).toThrow()
    for (const context of [{ workId: null }, { documentId: 'sibling' }, { documentRevision: 8 }])
      expect(() => proseLocation(catalog, { ...title, context: { ...title.context, ...context } })).toThrow()
    for (const change of [{ revision: 8 }, { occurrence: 'wrong' },
      { selection: { ...title.selection!, field: 'text' } }, { selection: target.selection }])
      expect(() => proseLocation(catalog, { ...title, ...change })).toThrow()
  })
})

describe('chapter search', () => {
  it('opens the retained item for a title hit or a reference without a selection', () => {
    for (const selection of [target.selection, null])
      expect(proseLocation(project, { ...target, selection }).chapter).toBe(work.chapters[1])
  })
  it('never guesses a missing or archived placement by matching the title', () => {
    for (const changes of [{ chapterId: null }, { chapterId: 'bin' }, { chapterId: 'other' },
      { workId: 'other' }, { documentId: 'other' }, { documentRevision: 8 }, { variantId: 'variant' }]) {
      expect(() => proseLocation(project, { ...target, context: { ...target.context, ...changes } })).toThrow()
    }
    expect(() => proseLocation(project, { ...target, revision: 8 })).toThrow()
    expect(() => proseLocation({ ...project, works: [{ ...work, sectioned: false }] }, target)).toThrow()
  })
  it('refuses offsets outside the exact UTF-16 title span', () => {
    for (const change of [{ start: -2 }, { start: 2.5 }, { end: 99 }, { text: '' }, { field: 'text' }]) {
      expect(() => proseLocation(project, { ...target, selection: { ...target.selection!, ...change } })).toThrow()
    }
  })
})
