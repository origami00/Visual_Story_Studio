import { expect, it } from 'vitest'
import { fromStructure, toStructureMove } from './structure'
import { moveScene, orderScenes } from './order'

function work() {
  const node = (id: string, order: number) => ({
    id, title: '同名场', summary: '', levelId: 'l2', order, parentId: 'chapter', archived: false, revision: 2,
  })
  const link = { id: 'l', nodeId: 'b', documentId: 'doc', chapterId: 'item', chapterTitle: '港口',
    chapterArchived: false }
  return {
    workId: 'w', templateId: 't', documentId: 'doc', revision: 5, documentRevision: 8,
    templates: [{ id: 't', levels: [{ id: 'l1', index: 1, allowChildren: true },
      { id: 'l2', index: 2, allowChildren: false }] }],
    nodes: [node('a', 2), { ...node('old', 2), archived: true }, node('b', 0),
      { ...node('chapter', 0), title: '第一章', levelId: 'l1', parentId: null }, node('c', 1)],
    links: [link, { ...link, id: 'l2', chapterId: 'more', chapterArchived: true }],
  }
}

it('projects by selected level identity even with duplicate titles, absent text and archived chapters', () => {
  const board = fromStructure('p', work(), 'l2')
  expect(board.structureOnly).toBe(true)
  expect(orderScenes(board).map(n => n.id)).toEqual(['b', 'c', 'a'])
  expect(board.chapterLinks?.map(l => [l.id, l.nodeId, l.chapterArchived]))
    .toEqual([['l', 'b', false], ['l2', 'b', true]])
  expect(board.nodes.find(n => n.id === 'c')?.documentIds).toEqual([])
  expect(() => fromStructure('p', work(), '同名场')).toThrow(/层级/)
})

it('translates exactly one move to an active sibling index after removing the source', () => {
  const view = work()
  const change = moveScene(fromStructure('p', view, 'l2'), 'b', 'a', 'after')!
  expect(toStructureMove('p', view, 'l2', change)).toEqual({
    workId: 'w', expectedRevision: 5, action: { kind: 'move', nodeId: 'b', parentId: 'chapter', index: 2 },
  })
  expect(view.nodes.map(n => n.id)).toEqual(['a', 'old', 'b', 'chapter', 'c'])
  expect(() => toStructureMove('p', view, 'l2', { ...change, orderedIds: ['a', 'c', 'b'] })).toThrow()
  expect(() => toStructureMove('other', view, 'l2', change)).toThrow()
  expect(() => toStructureMove('p', { ...view, revision: 6 }, 'l2', change)).toThrow()
  expect(() => toStructureMove('p', { ...view, documentRevision: 10 }, 'l2', change)).toThrow()
  view.nodes[0].revision++
  expect(() => toStructureMove('p', view, 'l2', change)).toThrow()
})

it('guards the active parent, depth, terminal and linked document boundaries', () => {
  const view = work()
  expect(() => fromStructure('p', { ...view, links: [{ ...view.links[0], documentId: 'foreign' }] }, 'l2')).toThrow()
  const chapter = view.nodes[3]
  chapter.archived = true
  expect(() => fromStructure('p', view, 'l2')).toThrow()
  chapter.archived = false
  view.templates[0].levels[0].allowChildren = false
  expect(() => fromStructure('p', view, 'l2')).toThrow()
  chapter.levelId = 'l2'
  expect(() => fromStructure('p', view, 'l2')).toThrow()
})
