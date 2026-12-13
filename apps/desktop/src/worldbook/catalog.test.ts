import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { expect, it } from 'vitest'
import { LoreEditor } from './LoreEditor'
import { loreFields, searchLore, validateLore } from './catalog'
import type { LoreEntity, WorldbookData } from './types'

const primary: LoreEntity = {
  id: 'a', projectId: 'p', revision: 3, worldId: 'island', entityType: '地理位置',
  name: '渡口', description: '旧城\r\n铜钟', sources: ['第七章 · 旧梦'],
  attributes: [{ name: '区号', value: 'Ａ１２' }],
}
const shared = { ...primary, id: 'b', worldId: null, name: '纪年', entityType: '历史背景' }
const alternative = { ...primary, id: 'c', worldId: 'moon', description: '梦境' }
const work = { id: 'first', type: 'work' as const, name: '原作', projectId: 'p', worldId: null, workId: null }
const use = { id: 'u', projectId: 'p', loreEntityId: 'a', targetType: 'work' as const,
  targetId: 'first', usageRole: '别称', alias: '夜灯港', contextNote: '' }
const world = { id: 'island', projectId: 'p', name: '海岛', revision: 1, worldType: 'main' as const,
  parentWorldId: null, description: '' }
const data: WorldbookData = {
  projectId: 'p', snapshot: 'v1', worlds: [world, { ...world, id: 'moon', name: '月球' }],
  entities: [primary, shared, alternative], relations: [], calendars: [], timelines: [],
  targets: [work, { ...work, id: 'second', name: '续作' }],
  usages: [use, { ...use, id: 'v', targetId: 'second', alias: '下弦' }], rules: [], history: [], proposals: [],
}
const all = { query: '', entityType: '', worldId: undefined, workId: null }

it('keeps a single canonical identity and limits work aliases to explicit usage in the selected work', () => {
  expect(searchLore(data, { ...all, query: '夜灯港' })).toEqual([])
  expect(searchLore(data, { ...all, workId: 'first', query: '下弦' })).toEqual([])
  expect(searchLore(data, { ...all, workId: 'first', query: '夜灯港' })).toEqual([primary])
  expect(searchLore(data, { ...all, workId: 'second' })).toEqual([primary])
  expect(searchLore(data, { ...all, workId: 'unknown' })).toEqual([])
  expect(primary.name).toBe('渡口')
})

it('includes shared knowledge in a world, distinguishes same names and searches confirmed fields', () => {
  expect(searchLore(data, { ...all, worldId: null })).toEqual([shared])
  expect(searchLore(data, { ...all, worldId: 'island' })).toEqual([primary, shared])
  expect(searchLore(data, { ...all, worldId: 'moon', query: '渡口' })).toEqual([alternative])
  expect(searchLore(data, { ...all, entityType: '历史背景' })).toEqual([shared])
  expect(searchLore(data, { ...all, query: ' 渡口  区号 a12 铜钟 旧梦 ' })).toEqual([primary])
  expect(searchLore(data, { ...all, query: '月球' })).toEqual([alternative])
  expect(primary.attributes[0].value).toBe('Ａ１２')
})

it('does not leak imported proposals, foreign records or aliases through ambiguous or dangling targets', () => {
  const otherWork = { ...work, type: 'document' as const, workId: 'second' }
  const sample: WorldbookData = {
    ...data, entities: [...data.entities, { ...primary, projectId: 'other', id: 'foreign' }],
    targets: [work, otherWork, ...data.targets.slice(1)],
    usages: [use, { ...use, id: 'u2', loreEntityId: 'b', targetType: 'document', alias: '文档中别称' },
      { ...use, id: 'u3', loreEntityId: 'b', targetId: 'missing' },
      { ...use, id: 'u4', loreEntityId: 'c', projectId: 'other' }],
    proposals: [{ id: 'new', projectId: 'p', revision: 1, entityId: null, baseRevision: null,
      stage: 'pending', fields: { ...primary, name: '待定渡口' } }],
  }
  expect(searchLore(sample, all)).toEqual(data.entities)
  expect(searchLore(sample, { ...all, workId: 'first' })).toEqual([primary])
  expect(searchLore(sample, { ...all, workId: 'second', query: '文档中别称' })).toEqual([shared])
  expect(searchLore({ ...sample, targets: [...sample.targets, work] }, { ...all, workId: 'first' })).toEqual([])
  expect(searchLore(sample, { ...all, query: '待定渡口' })).toEqual([])
})

it('proposes editable fields only, preserving authored names, source order and mixed line endings', () => {
  const raw = { ...primary, name: '　𠮷站 ', attributes: [{ name: '来历', value: '甲\r\n\n乙', extra: 'private' }] }
  const draft = loreFields(raw)
  expect(draft).toEqual({
    name: '　𠮷站 ', description: '旧城\r\n铜钟', worldId: 'island', entityType: '地理位置',
    sources: ['第七章 · 旧梦'], attributes: [{ name: '来历', value: '甲\r\n\n乙' }],
  })
  const copy = loreFields(draft)
  expect(copy.attributes[0]).not.toBe(draft.attributes[0])
  expect(copy.sources).not.toBe(draft.sources)
  expect(() => validateLore(data, { ...draft, entityType: '地方风物', worldId: null })).not.toThrow()
})

it('refuses a missing world, a foreign world and ambiguous world identities', () => {
  expect(() => validateLore(data, { ...primary, worldId: 'gone' })).toThrow(/世界/)
  expect(() => validateLore({ ...data, worlds: [{ ...world, projectId: 'other' }] }, primary)).toThrow(/世界/)
  expect(() => validateLore({ ...data, worlds: [world, world] }, primary)).toThrow(/世界/)
})

it.each([
  { name: '　 ' }, { entityType: '' }, { description: '删\0尾' }, { name: '甲\n乙' },
  { attributes: [{ name: ' ', value: 'x' }] },
  { attributes: [{ name: '来历', value: '甲' }, { name: ' 来历 ', value: '乙' }] },
  { attributes: [{ name: '来历', value: '\ud800' }] },
  { sources: ['甲', ' 甲 '] }, { sources: ['  '] }, { sources: ['失\0效'] },
])('rejects invalid draft fields without editing canonical records (#%#)', patch => {
  expect(() => validateLore(data, { ...primary, ...patch })).toThrow(/设定|属性|来源/)
  expect(data.entities[0].description).toBe('旧城\r\n铜钟')
})

it('shows editable, unconfirmed input with origins intact and no foreign world options', () => {
  const props = {
    data: { ...data, worlds: [...data.worlds, { ...world, id: 'foreign', projectId: 'other', name: '域外名字' }] },
    draft: { ...loreFields(primary), name: '拟议新港' }, onChange() {}, onSubmit() {}, onCancel() {}, disabled: false,
  }
  const html = renderToStaticMarkup(createElement(LoreEditor, props))
  for (const label of ['拟议新港', '归属世界', '项目通用', '海岛', '第七章 · 旧梦', '添加属性', '添加来源', '提交提案']) {
    expect(html).toContain(label)
  }
  expect(html).not.toContain('域外名字')
  const invalid = renderToStaticMarkup(createElement(LoreEditor, { ...props, draft: { ...props.draft, name: ' ' } }))
  expect(invalid).toContain('请填写有效的设定名称。')
})
