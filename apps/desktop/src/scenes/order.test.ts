import { expect, it } from 'vitest'
import { moveScene, orderScenes } from './order'
import type { SceneBoardData, SceneNode } from './types'

const scope = { projectId: 'project', workId: 'work', templateId: 'template', snapshot: 'v3' }

const node = (id: string, sortOrder: number, parentId: string | null = null, isScene = true): SceneNode => ({
  id, parentId, sortOrder, isScene, workId: scope.workId, templateId: scope.templateId,
  levelId: isScene ? 'scene' : 'container', title: id, revision: 1, summary: '', status: 'draft',
  goal: '', conflict: '', outcome: '', time: '', place: '', progress: 0,
  characterIds: [], eventIds: [], documentIds: [],
})

const board = (...nodes: SceneNode[]): SceneBoardData => ({
  ...scope, nodes, characters: [], events: [], documents: [], clues: [], statuses: [{ id: 'draft', name: '初稿' }],
})

it('follows the whole ancestor path in numeric order without changing the input', () => {
  const data = board(
    node('d', 0, 'finale'),
    node('b', 10, 'first'),
    node('c', -10, 'after'),
    node('first', 2, 'opening', false),
    node('opening', 2, null, false),
    node('after', 10, 'opening', false),
    node('a', 2, 'first'),
    node('finale', 10, null, false),
  )
  const before = structuredClone(data)
  expect(orderScenes(data).map(scene => scene.id)).toEqual(['a', 'b', 'c', 'd'])
  expect(data).toEqual(before)
})

it.each([
  ['missing project', { ...board(), projectId: '' }],
  ['missing snapshot', { ...board(), snapshot: ' ' }],
  ['different work', board({ ...node('a', 0), workId: 'other' })],
  ['different template', board({ ...node('a', 0), templateId: 'other' })],
  ['missing id', board(node('', 0))],
  ['duplicate id', board(node('a', 0), node('a', 1))],
  ['same root order', board(node('a', 1), node('b', 1))],
  ['same child order', board(node('p', 0, null, false), node('a', 0, 'p'), node('b', 0, 'p'))],
  ['unsafe order', board(node('a', Number.MAX_SAFE_INTEGER + 1))],
  ['fractional order', board(node('a', 0.5))],
  ['invalid revision', board({ ...node('a', 0), revision: 0 })],
  ['missing level', board({ ...node('a', 0), levelId: ' ' })],
  ['missing parent', board(node('a', 0, 'gone'))],
  ['self-parent', board(node('a', 0, 'a'))],
  ['detached cycle behind a valid scene', board(node('a', 0), node('b', 0, 'c', false), node('c', 0, 'b', false))],
] as const)('rejects a damaged snapshot with %s', (_, data) => {
  expect(() => orderScenes(data)).toThrow(/[\u4e00-\u9fff]/)
})

it('traverses a deep story without consuming the call stack', () => {
  const nodes = Array.from({ length: 12_000 }, (_, i) => node(String(i), 0, i ? String(i - 1) : null, i === 11_999))
  expect(orderScenes({ ...board(), nodes }).map(n => n.id)).toEqual(['11999'])
})

it('moves a scene after its sibling and guards all original slots, including non-scenes', () => {
  const data = board(
    node('c', 12, 'p'), node('p', 0, null, false), node('a', 0, 'p'),
    { ...node('note', 4, 'p', false), revision: 3 }, node('b', 5, 'p'), node('other', 1),
  )
  const before = structuredClone(data)
  expect(moveScene(data, 'a', 'c', 'after')).toEqual({
    ...scope, kind: 'move', nodeId: 'a', parentId: 'p',
    expected: [
      { id: 'a', sortOrder: 0, revision: 1 },
      { id: 'note', sortOrder: 4, revision: 3 },
      { id: 'b', sortOrder: 5, revision: 1 },
      { id: 'c', sortOrder: 12, revision: 1 },
    ],
    orderedIds: ['b', 'note', 'c', 'a'],
  })
  expect(data).toEqual(before)
})

it('moves a root scene before the first slot and ignores drops that preserve scene order', () => {
  const data = board(node('a', 0), node('skip', 1, null, false), node('b', 2), node('c', 3))
  expect(moveScene(data, 'c', 'a', 'before')).toMatchObject({
    parentId: null, orderedIds: ['c', 'skip', 'a', 'b'],
  })
  expect(moveScene(data, 'a', 'b', 'before')).toBeNull()
  expect(moveScene(data, 'b', 'a', 'after')).toBeNull()
  expect(moveScene(data, 'c', 'c', 'before')).toBeNull()
})

it('rejects invalid moves without emitting a partial sibling command', () => {
  const data = board(node('p', 0, null, false), node('a', 1), node('b', 2), node('c', 0, 'p'))
  expect(() => moveScene(data, 'a', 'c', 'before')).toThrow(/同一上级/)
  expect(() => moveScene(data, 'p', 'a', 'before')).toThrow(/场景/)
  expect(() => moveScene(data, 'a', 'p', 'after')).toThrow(/场景/)
  expect(() => moveScene(data, 'a', 'gone', 'before')).toThrow(/场景/)
  expect(() => moveScene(data, 'gone', 'gone', 'after')).toThrow(/场景/)
  expect(() => moveScene({ ...data, snapshot: '' }, 'a', 'b', 'after')).toThrow(/场序/)
})
