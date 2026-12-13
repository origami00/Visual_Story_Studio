import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { editScene, sceneFields } from './draft'
import { SceneInspector } from './SceneInspector'
import type { SceneBoardData, SceneFields, SceneNode } from './types'

const fields: SceneFields = {
  title: '风起时', summary: '  码头\r\n\r\n灯灭。\n', goal: '候船', conflict: '潮水上涨',
  outcome: '转身离开', time: '夜', place: '码头', status: 'draft', progress: 35,
  characterIds: ['actor'], eventIds: ['tide'], documentIds: ['doc-a', 'doc-b'],
}
const node: SceneNode = {
  id: 'scene', workId: 'work', templateId: 'novel', levelId: 'level', parentId: null,
  sortOrder: 1, revision: 4, isScene: true, ...fields,
}

const scope = { projectId: 'project', workId: 'work', templateId: 'novel', snapshot: 'opaque' }
const link = (id: string) => ({ id, name: id, workId: 'work', projectId: 'project' })
const board: SceneBoardData = {
  ...scope, nodes: [node], characters: [link('actor')], events: [link('tide')],
  documents: [link('doc-a'), link('doc-b')], statuses: [{ id: 'draft', name: '草稿' }], clues: [],
}

describe('scene inspector', () => {
  it('opens a standalone draft with all line breaks and only editable fields', () => {
    const draft = sceneFields(node)
    expect(draft).toStrictEqual(fields)
    expect(draft.documentIds).not.toBe(node.documentIds)
  })

  it('submits just the selected node revision and editable fields within the original snapshot', () => {
    const changed = { ...fields, title: '雾中候船', progress: 100 }
    const passedThrough = { ...node, ...changed, revision: 42 }
    const result = editScene(board, node.id, passedThrough)
    expect(result).toStrictEqual({
      ...scope, kind: 'edit', nodeId: 'scene', revision: 4, fields: changed,
    })
  })

  it('does not save against a missing, ambiguous, stale or out-of-scope scene', () => {
    for (const change of [
      { nodes: [] }, { nodes: [node, node] }, { nodes: [{ ...node, isScene: false }] },
      { nodes: [{ ...node, revision: 0 }] }, { templateId: 'other' }, { workId: 'other' }, { snapshot: '' },
    ]) {
      expect(() => editScene({ ...board, ...change }, node.id, fields)).toThrow(/场景/)
    }
  })

  it('retains an invalid draft but prevents submitting invalid text, status and progress', () => {
    for (const changes of [
      { title: ' 　' }, { title: '第一行\n第二行' }, { status: 'retired' },
      { outcome: '未完\udc00' }, { time: '\0' },
      { progress: -1 }, { progress: 101 }, { progress: NaN }, { progress: 0.5 },
    ]) {
      const value = Object.freeze({ ...fields, ...changes })
      expect(() => editScene(board, node.id, value)).toThrow(/标题|状态|进度|字符/)
    }
    const valid = { ...fields, summary: '\t 🌉\r\n\r\n', progress: 0 }
    expect(editScene(board, node.id, valid).fields).toStrictEqual(valid)
  })

  it('rejects missing, ambiguous, duplicate and out-of-scope references', () => {
    const run = (context: Partial<SceneBoardData>, changes: Partial<SceneFields> = {}) =>
      editScene({ ...board, ...context }, node.id, { ...fields, ...changes })
    expect(() => run({ characters: [{ ...link('actor'), projectId: 'elsewhere' }] })).toThrow(/人物/)
    expect(() => run({ events: [{ ...link('tide'), workId: 'elsewhere' }] })).toThrow(/事件/)
    expect(() => run({ documents: [link('doc-b')] })).toThrow(/正文/)
    expect(() => run({ documents: [...board.documents, link('doc-b')] })).toThrow(/正文/)
    expect(() => run({}, { characterIds: ['actor', 'actor'] })).toThrow(/人物/)
    expect(() => run({}, { documentIds: ['tide'] })).toThrow(/正文/)
    expect(run({}, { documentIds: ['doc-b'], characterIds: [] }).fields).toMatchObject({
      documentIds: ['doc-b'], characterIds: [], eventIds: ['tide'],
    })
  })

  it('shows the unsaved draft and selectable names, hiding unrelated project data', () => {
    const projectChoices = {
      ...board, characters: [
        ...board.characters, { ...link('new'), name: '同作品人物' },
        { ...link('alien'), projectId: 'other', name: '其它项目人物' },
      ],
    }
    const noop = () => {}
    const html = renderToStaticMarkup(createElement(SceneInspector, {
      board: projectChoices, node, draft: { ...fields, title: '暂存中的标题' }, dirty: true,
      disabled: false, onChange: noop, onSave: noop, onDiscard: noop,
    }))
    expect(html).toContain('暂存中的标题')
    expect(html).toContain('同作品人物')
    expect(html).not.toContain('其它项目人物')
  })
})
