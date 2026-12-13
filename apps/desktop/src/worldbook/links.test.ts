import { expect, it } from 'vitest'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { LinkPanel } from './LinkPanel'
import { linkCommand, validateLinks } from './links'
import type { WorldbookData } from './types'

function sample(): WorldbookData {
  const stamp = { projectId: 'project', revision: 3 }
  const world = { ...stamp, worldType: 'main' as const, parentWorldId: null, description: '' }
  const entity = { ...stamp, name: '听潮塔', description: '', entityType: '建筑', attributes: [], sources: [] }
  return {
    projectId: 'project', snapshot: 'v7', calendars: [], rules: [], timelines: [], proposals: [], history: [],
    worlds: [{ ...world, id: 'land', name: '陆地' }, { ...world, id: 'sea', name: '镜海' }],
    entities: [{ ...entity, id: 'a', worldId: 'land' }, { ...entity, id: 'b', worldId: 'sea', revision: 8 }],
    relations: [{ id: 'r', projectId: 'project', sourceEntityId: 'b', targetEntityId: 'a',
      relationType: '映照', description: '退潮时重合' }],
    targets: [
      { projectId: 'project', type: 'work', id: 'w', workId: null, worldId: null, name: '渡海记' },
      { projectId: 'project', type: 'work', id: 'w2', workId: 'w2', worldId: null, name: '回潮' },
      { projectId: 'project', type: 'document', id: 'w', workId: 'w2', worldId: 'sea', name: '潮汐表' },
    ],
    usages: [{ id: 'u', projectId: 'project', loreEntityId: 'a', targetType: 'document', targetId: 'w',
      usageRole: '背景', alias: '旧海关', contextNote: '回忆中的旧名' }],
  }
}

it('accepts namesakes in different worlds but requires the exact target type in this project', () => {
  const data = sample()
  expect(() => validateLinks(data)).not.toThrow()
  expect(() => validateLinks({ ...data, targets: data.targets.slice(0, 2) })).toThrow(/目标/)
  expect(() => validateLinks({ ...data, targets: [...data.targets,
    { ...data.targets[2], id: 'extra', projectId: 'foreign' }] })).toThrow(/项目/)
})

it('requires an explicit work for a story node or document, including unused choices', () => {
  const data = sample()
  for (const type of ['document', 'storyNode'] as const) {
    const target = { ...data.targets[2], type, workId: null }
    expect(() => validateLinks({ ...data, targets: [target], usages: [] })).toThrow(/作品/)
  }
})

it('rejects ambiguous, self-referential or dangling links without mutating the source', () => {
  const data = sample()
  const relation = data.relations[0]
  for (const bad of [
    { targets: [...data.targets, data.targets[2]] },
    { targets: [{ ...data.targets[0], workId: 'w2' }], usages: [] },
    { targets: [{ ...data.targets[2], workId: 'unknown' }] },
    { targets: [{ ...data.targets[2], workId: null, worldId: 'elsewhere' }] },
    { entities: [{ ...data.entities[0], projectId: 'other' }, data.entities[1]] },
    { entities: [...data.entities, data.entities[0]] },
    { worlds: [data.worlds[1]] },
    { relations: [{ ...relation, sourceEntityId: 'a' }] },
    { relations: [{ ...relation, sourceEntityId: 'missing' }] },
    { relations: [{ ...relation, relationType: '' }] },
    { usages: [{ ...data.usages[0], loreEntityId: 'missing' }] },
  ]) expect(() => validateLinks({ ...data, ...bad })).toThrow()
  expect(data).toEqual(sample())
})

it('keeps both endpoint revisions and direction across worlds; a proposal is never a fact', () => {
  const data = sample()
  const draft = { kind: 'relate' as const, targetEntityId: 'b', relationType: '投影', description: '水面\n\n𠮷' }
  expect(linkCommand(data, 'a', draft)).toEqual({
    ...draft, entityId: 'a', revision: 3, projectId: 'project', snapshot: 'v7', targetRevision: 8,
  })
  expect(() => linkCommand(data, 'a', { ...draft, targetEntityId: 'a' })).toThrow()
  expect(() => linkCommand(data, 'missing', draft)).toThrow()
  expect(() => linkCommand({ ...data, proposals: [{ id: 'proposed', revision: 1, stage: 'pending',
    projectId: 'project', fields: data.entities[0], entityId: null, baseRevision: null }] },
    'a', { ...draft, targetEntityId: 'proposed' })).toThrow()
  expect(() => linkCommand({ ...data, snapshot: '' }, 'a', draft)).toThrow()
  expect(() => linkCommand({ ...data, entities: [data.entities[0], { ...data.entities[1], revision: 0 }] },
    'a', draft)).toThrow()
})

it('keeps work-local names out of the canonical entity and emits only allowed fields', () => {
  const data = sample()
  const draft = { kind: 'use' as const, targetType: 'work' as const, targetId: 'w', usageRole: '地标',
    alias: '东渡关', contextNote: '　当地称谓' }
  const attempt = { ...draft, name: '不应写回', revision: 9, projectId: 'other' }
  expect(linkCommand(data, 'a', attempt)).toEqual({
    ...draft, entityId: 'a', revision: 3, projectId: 'project', snapshot: 'v7',
  })
  expect(() => linkCommand(data, 'a', { ...draft, targetType: 'storyNode' })).toThrow()
  expect(() => linkCommand(data, 'a', { ...draft, usageRole: '　' })).toThrow()
  expect(() => linkCommand(data, 'a', { ...draft, alias: '隔\0离' })).toThrow()
  expect(() => linkCommand(data, 'a', { ...draft, contextNote: '坏\ud800' })).toThrow()
  expect(data).toEqual(sample())
})

it('preserves direction and both worlds; the document and work with the same ID remain separate', () => {
  const data = sample()
  const origin = data.entities[0]
  data.usages = [...data.usages, { ...data.usages[0], id: 'u2', targetType: 'work', alias: '潮汛台' }]
  const markup = renderToStaticMarkup(createElement(LinkPanel, {
    data, entity: origin, disabled: false, readOnly: true, onDirtyChange() {}, onSubmit() {}, onSelect() {},
  }))
  const text = markup.replace(/<[^>]*>/g, '')
  expect(text).toMatch(/镜海.*映照.*陆地/)
  for (const label of ['潮汐表', '回潮', '渡海记', '旧海关', '潮汛台', '回忆中的旧名']) {
    expect(text).toContain(label)
  }
  expect(text).not.toMatch(/添加关系|添加引用/)
})
