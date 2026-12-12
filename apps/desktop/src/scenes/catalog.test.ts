import { expect, it } from 'vitest'
import { indexScenes } from './catalog'
import type { SceneBoardData, SceneNode } from './types'

const actor = { id: 'person', name: '周末', workId: 'w', projectId: 'p' }
const node: SceneNode = {
  id: 's', workId: 'w', templateId: 't', levelId: 'scene', isScene: true, revision: 2, sortOrder: 0,
  parentId: null, title: '靠岸', summary: '潮汐降落', status: 'draft', goal: '', conflict: '', outcome: '',
  time: '', place: '二号码头', progress: 45, characterIds: ['person'], documentIds: [], eventIds: [],
}
const board: SceneBoardData = {
  projectId: 'p', workId: 'w', templateId: 't', snapshot: 'first', nodes: [node],
  statuses: [{ id: 'draft', name: '初稿' }], characters: [actor], events: [], documents: [], clues: [],
}

it('rejects out-of-scope choices before they can appear in the inspector or search', () => {
  expect(() => indexScenes({ ...board, characters: [{ ...actor, workId: 'another' }] })).toThrow(/作品/)
  expect(() => indexScenes({ ...board, events: [{ ...actor, projectId: 'elsewhere' }] })).toThrow(/项目/)
  expect(() => indexScenes({ ...board, documents: [actor, actor] })).toThrow(/重复/)
})

it('finds a scene by its parent, exact links or text while preserving the supplied narrative order', () => {
  const section = { ...node, isScene: false, levelId: 'part', id: 'part', title: '第３章' }
  const scene = { ...node, parentId: 'part', eventIds: ['event'], documentIds: ['ms'] }
  const other = { ...node, id: 'b', sortOrder: 5, status: 'review', characterIds: [] }
  const catalog = indexScenes({
    ...board, nodes: [section, scene, other],
    statuses: [...board.statuses, { id: 'review', name: '审阅' }],
    events: [{ ...actor, id: 'event', name: '潮水倒流' }],
    documents: [{ ...actor, id: 'ms', name: 'Draft B' }],
  })
  const order = [other, scene]
  for (const text of ['第3章', ' 周末 ', '潮水倒流', 'draft B']) {
    expect(catalog.filter(order, text, '')).toEqual([scene])
  }
  expect(catalog.filter(order, '号码头', '')).toEqual([other, scene])
  expect(catalog.filter(order, '潮汐', 'review')).toEqual([other])
  expect(catalog.filter(order, 'person', '')).toEqual([])
})

it('refuses incomplete projections instead of silently removing unavailable relationships', () => {
  expect(() => indexScenes({ ...board, characters: [] })).toThrow(/关联/)
  expect(() => indexScenes({ ...board, nodes: [{ ...node, eventIds: ['event'] }] })).toThrow(/关联/)
  expect(() => indexScenes({ ...board, snapshot: ' ' })).toThrow(/快照/)
  expect(() => indexScenes({ ...board, nodes: [{ ...node, status: 'missing' }] })).toThrow(/状态/)
  expect(() => indexScenes({ ...board, nodes: [{ ...node, progress: -1 }] })).toThrow(/进度/)
})
