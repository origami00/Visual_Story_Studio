import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { expect, it } from 'vitest'
import { CluePanel } from './CluePanel'
import { clueCommand, validateClues } from './clues'
import type { SceneBoardData, SceneClue, SceneNode } from './types'

function scene(id: string, sortOrder: number): SceneNode {
  return {
    id, sortOrder, revision: 3 + sortOrder, workId: 'work', templateId: 'novel',
    levelId: 'scene', parentId: null, isScene: true, title: '旧车站', summary: '',
    status: 'draft', progress: 0, goal: '', conflict: '', outcome: '', time: '', place: '',
    characterIds: [], eventIds: [], documentIds: [],
  }
}

const note: SceneClue = { id: 'note', workId: 'work', sourceId: 'b', text: '怀表为何停在三点？', targetId: null }
const board: SceneBoardData = {
  projectId: 'project', workId: 'work', templateId: 'novel', snapshot: 'v2',
  nodes: [scene('a', 1), scene('b', 2)], clues: [note],
  characters: [], events: [], documents: [], statuses: [{ id: 'draft', name: '初稿' }],
}

it('rejects a payoff in the setup scene itself', () => {
  expect(() => validateClues({ ...board, clues: [{ ...note, targetId: 'b' }] })).toThrow(/同一场/)
})

it.each([
  { clues: [note, note] },
  { clues: [{ ...note, id: ' ' }] },
  { clues: [{ ...note, workId: 'other' }] },
  { clues: [{ ...note, text: '　\n' }] },
  { clues: [{ ...note, sourceId: 'missing' }] },
  { clues: [{ ...note, targetId: 'missing' }] },
  { clues: [{ ...note, targetId: 'a' }], nodes: [{ ...scene('a', 1), isScene: false }, scene('b', 2)] },
  { clues: [{ ...note, targetId: 'a' }], nodes: [{ ...scene('a', 1), workId: 'other' }, scene('b', 2)] },
  { clues: [note], nodes: [{ ...scene('b', 2), templateId: 'other' }] },
])('rejects invalid notes and out-of-scope endpoints (#%#)', invalid => {
  expect(() => validateClues({ ...board, ...invalid })).toThrow(/线索|场景/)
})

it('allows distinct notes to use the same pair of scenes in reverse narrative order', () => {
  const payoff = { ...note, targetId: 'a' }
  expect(() => validateClues({ ...board, clues: [payoff, { ...payoff, id: 'second', text: '车票上的日期' }] })).not.toThrow()
})

const scope = { projectId: 'project', workId: 'work', templateId: 'novel', snapshot: 'v2' }
const resolved = { ...board, clues: [{ ...note, targetId: 'a' }] }

it('records the original text and source revision without assuming a payoff', () => {
  const text = '　𠮷说：“三点。”\n别忘了时差'
  expect(clueCommand(board, { kind: 'addClue', nodeId: 'a', text })).toEqual({
    ...scope, kind: 'addClue', nodeId: 'a', revision: 4, text,
  })
  expect(() => clueCommand(board, { kind: 'addClue', nodeId: 'a', text: '　 ' })).toThrow()
})

it('resolves and reopens by stable IDs and both revisions even with identical titles', () => {
  const endpoints = { ...scope, nodeId: 'b', revision: 5, clueId: 'note', targetId: 'a', targetRevision: 4 }
  expect(clueCommand(board, { kind: 'resolveClue', clueId: 'note', targetId: 'a' })).toEqual({
    ...endpoints, kind: 'resolveClue',
  })
  expect(clueCommand(resolved, { kind: 'reopenClue', clueId: 'note' })).toEqual({
    ...endpoints, kind: 'reopenClue',
  })
  expect(board.clues[0].targetId).toBeNull()
  expect(resolved.clues[0].targetId).toBe('a')
})

it('rejects invalid transitions and stale endpoints', () => {
  const request = { kind: 'resolveClue', clueId: 'note', targetId: 'a' } as const
  expect(() => clueCommand(board, { ...request, targetId: 'b' })).toThrow()
  expect(() => clueCommand(board, { ...request, targetId: 'gone' })).toThrow()
  expect(() => clueCommand(board, { ...request, clueId: 'gone' })).toThrow()
  expect(() => clueCommand(resolved, request)).toThrow()
  expect(() => clueCommand(board, { kind: 'reopenClue', clueId: 'note' })).toThrow()
})

it('opens on outstanding clues, distinguishes same-title scenes and keeps unsent text visible', () => {
  const data = { ...board, clues: [note, { ...note, id: 'past', text: '已找回的行李', targetId: 'a' }] }
  const markup = renderToStaticMarkup(createElement(CluePanel, {
    board: data, scenes: data.nodes, node: data.nodes[0], text: '昨夜的钟声',
    onTextChange() {}, onSelect() {}, onSubmit() {}, disabled: false,
  }))
  expect(markup).toContain('昨夜的钟声')
  expect(markup).toContain('第 1 场')
  expect(markup).toContain('第 2 场')
  expect(markup).toContain(note.text)
  expect(markup).not.toContain('已找回的行李')
})
