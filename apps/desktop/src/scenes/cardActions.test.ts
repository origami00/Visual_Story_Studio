import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { expect, it } from 'vitest'
import { cardDrop, cardShortcut } from './cardActions'
import { SceneCards } from './SceneCards'

const start = { id: 'a', workId: 'work', templateId: 'novel', parentId: 'chapter' }
const scenes = [
  start,
  { ...start, id: 'a1', parentId: 'a' },
  { ...start, id: 'b' },
  { ...start, id: 'c', parentId: 'next-chapter' },
]

it('moves a whole scene past the next sibling without targeting a nested scene or another chapter', () => {
  const down = { key: 'ArrowDown', altKey: true }
  expect(cardShortcut(scenes, 0, down, true)).toEqual({ targetId: 'b', side: 'after' })
  expect(cardShortcut(scenes, 2, { key: 'ArrowUp', altKey: true }, true)).toEqual({ targetId: 'a', side: 'before' })
  expect(cardShortcut(scenes, 2, down, true)).toBeNull()
})

it('does not reorder filtered scenes or intercept unrelated shortcuts, held keys or IME input', () => {
  const down = { key: 'ArrowDown', altKey: true }
  expect(cardShortcut(scenes, 0, down, false)).toBeNull()
  for (const extra of [{ altKey: false }, { shiftKey: true }, { ctrlKey: true }, { metaKey: true },
    { key: 'ArrowLeft' }, { repeat: true }, { isComposing: true }, { keyCode: 229 }]) {
    expect(cardShortcut(scenes, 0, { ...down, ...extra }, true)).toBeNull()
  }
})

const box = { left: 20, top: 50, width: 260, height: 100 }
it('shows the matching insertion side across a row of cards or down a stack', () => {
  const point = { x: 45, y: 120 }
  expect(cardDrop(start, scenes[2], point, box, true)).toEqual({ targetId: 'b', side: 'before' })
  expect(cardDrop(start, scenes[2], point, box, false)).toEqual({ targetId: 'b', side: 'after' })
  expect(cardDrop(start, scenes[2], { x: 150, y: 60 }, box, true)).toEqual({ targetId: 'b', side: 'after' })
})

it('rejects a drop outside the card, on itself, in another branch or in another work', () => {
  const point = { x: 75, y: 80 }
  for (const to of [start, scenes[1], scenes[3], { ...scenes[2], workId: 'other' },
    { ...scenes[2], templateId: 'other' }]) {
    expect(cardDrop(start, to, point, box, true)).toBeNull()
  }
  expect(cardDrop(start, scenes[2], { x: 280, y: 70 }, box, false)).toBeNull()
  expect(cardDrop(start, scenes[2], { x: 100, y: 49 }, box, true)).toBeNull()
})

it('preserves the original number after filtering and never reports unknown progress as zero', () => {
  const first = { ...start, parentId: null, isScene: true, sortOrder: 1, revision: 1, levelId: 'scene',
    title: '海岸', summary: '', status: 'draft', progress: 0, goal: '', conflict: '', outcome: '', time: '',
    place: '', characterIds: [], eventIds: [], documentIds: [] }
  const second = { ...first, id: 'b', title: '日出', summary: '雨停了。', sortOrder: 2 }
  const board = { projectId: 'p', workId: 'work', templateId: 'novel', snapshot: 'v1', nodes: [first, second],
    characters: [], events: [], documents: [], clues: [], statuses: [{ id: 'draft', name: '草稿' }] }
  const props = { scenes: board.nodes, visible: [second], selectedId: 'b', disabled: false, canMove: true,
    onSelect() {}, onMove() {} }
  const projection = { ...board, structureOnly: true as const }
  const reading = renderToStaticMarkup(createElement(SceneCards, { ...props, view: 'list', board: projection }))
  expect(reading).toContain('第 2 场')
  expect(reading).toContain('雨停了。')
  expect(reading).not.toMatch(/海岸|草稿|0%|Alt\+Arrow|未选人物|未设时间地点/)
  const full = renderToStaticMarkup(createElement(SceneCards, { ...props, view: 'cards', board }))
  expect(full).toContain('草稿')
  expect(full).toContain('0%')
})
