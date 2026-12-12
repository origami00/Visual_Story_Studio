import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { expect, it } from 'vitest'
import { RulePanel } from './RulePanel'
import { resolveRules } from './rules'
import type { SettingRule, WorldbookData } from './types'

const root: SettingRule = {
  id: 'a', projectId: 'p', revision: 1, name: '潮汐', description: '每晚涨潮', conditions: '日落后',
  consequences: '渡口关闭', ruleScope: 'project', worldId: null, timelineId: null, ruleSetId: 'tide',
  inheritanceMode: 'inherit', supersedesRuleId: null, priority: 10, conflictStatus: 'clear',
  resolutionNote: null, conflictsWith: [],
}
const local: SettingRule = {
  ...root, id: 'b', ruleScope: 'world', worldId: 'port', description: '满月例外', priority: 1,
  inheritanceMode: 'override', supersedesRuleId: 'a',
}
const future: SettingRule = {
  ...root, id: 'c', ruleScope: 'timeline', timelineId: 'dawn', description: '日出后一小时仍封航',
  inheritanceMode: 'extend', supersedesRuleId: 'b',
}

function book(...rules: SettingRule[]): WorldbookData {
  return {
    projectId: 'p', snapshot: 'v', entities: [], usages: [], targets: [], history: [],
    calendars: [], relations: [], proposals: [], rules,
    worlds: ['port', 'island'].map(id => ({
      id, projectId: 'p', name: id, description: '', revision: 1, worldType: 'main', parentWorldId: null,
    })),
    timelines: [{ id: 'dawn', name: '晨曦', projectId: 'p', worldId: 'port' }],
  }
}

it('flags a timeline extension of an ancestor that the selected world has already disabled', () => {
  const disabled = { ...local, inheritanceMode: 'disable' as const }
  const extension = { ...future, supersedesRuleId: root.id }
  const result = resolveRules(book(extension, disabled, root), 'port', 'dawn')
  expect(result.effective).toEqual([])
  expect(result.conflicts.find(c => c.ruleIds.includes(extension.id))?.status).toBe('unresolved')
})

it('inherits project defaults, isolates other worlds and keeps only the selected timeline', () => {
  const world = { ...local, inheritanceMode: 'inherit' as const, supersedesRuleId: null }
  const line = { ...future, inheritanceMode: 'inherit' as const, supersedesRuleId: null }
  const data = book(line, world, root)
  expect(resolveRules(data, null, null).effective).toEqual([root])
  expect(resolveRules(data, 'island', null).effective).toEqual([root])
  expect(resolveRules(data, 'port', null).effective).toEqual([root, world])
  expect(resolveRules(data, 'port', 'dawn').effective).toEqual([root, world, line])
})

it('requires explicit replacement, preserves the source chain and supports extension and disabling', () => {
  const data = book(future, local, root)
  const result = resolveRules(data, 'port', 'dawn')
  expect(result.effective).toEqual([local, future])
  expect(result.entries.find(item => item.rule.id === 'c')?.chain).toEqual([root, local, future])
  expect(result.entries.find(item => item.rule.id === 'a')?.state).toBe('overridden')
  const mute = { ...future, inheritanceMode: 'disable' as const }
  const disabled = resolveRules(book(local, mute, root), 'port', 'dawn')
  expect(disabled.effective).toEqual([])
  expect(disabled.entries.find(item => item.rule.id === 'b')?.state).toBe('disabled')
  expect(resolveRules(data, 'port', null).effective).toEqual([local])
  expect(data.rules).toEqual([future, local, root])
})

it('rejects invalid projects, dangling or cyclic source chains and mismatched selection', () => {
  for (const data of [
    book(root, root), book({ ...root, projectId: 'foreign' }), book({ ...root, worldId: 'port' }),
    book({ ...local, worldId: 'gone' }, root), book({ ...future, timelineId: 'gone' }),
    book(local), book({ ...local, supersedesRuleId: 'c' }, future),
    book(root, { ...local, worldId: 'island' }, future),
    book({ ...root, priority: NaN }), book({ ...root, ruleSetId: ' ' }),
  ]) expect(() => resolveRules(data, 'port', null)).toThrow()
  expect(() => resolveRules(book(root), 'island', 'dawn')).toThrow()
  expect(() => resolveRules(book(root), null, 'dawn')).toThrow()
  expect(() => resolveRules(book(root), 'unknown', null)).toThrow()
})

it('exposes both sides of an explicit conflict and never chooses by record order', () => {
  const b = { ...local, conflictsWith: ['other'] }
  const c = { ...local, id: 'other', conflictsWith: [b.id] }
  const first = resolveRules(book(root, b, c), 'port', null)
  expect(first).toEqual(resolveRules(book(c, b, root), 'port', null))
  expect(first.conflicts).toMatchObject([{ ruleIds: ['b', 'other'], status: 'unresolved' }])
  expect(first.effective).toEqual([root])
  expect(resolveRules(book(root, b, c), 'island', null).conflicts).toEqual([])
})

it('retains host conflict status without inferring collisions from names or ranking different sets', () => {
  const clear = { ...root, id: 'second' }
  const high = { ...root, id: 'high', priority: 40 }
  const other = { ...root, id: 'other', ruleSetId: 'z', priority: 99 }
  expect(resolveRules(book(other, high, clear, root), null, null).effective).toEqual([high, root, clear, other])
  const flag = { ...local, conflictStatus: 'conflicted' as const }
  const result = resolveRules(book(root, flag, future), 'port', 'dawn')
  expect(result.conflicts).toMatchObject([{ ruleIds: ['b'], status: 'conflicted' }])
  expect(result.effective).toEqual([root])
  expect(result.entries.find(e => e.rule.id === 'c')?.state).toBe('conflict')
  const decided = { ...local, conflictStatus: 'resolved' as const, resolutionNote: '码头例外' }
  expect(resolveRules(book(root, decided), 'port', null).effective).toEqual([decided])
})

it('refuses broken conflict links and does not invent an implicit winner across different priorities', () => {
  for (const conflictsWith of [['gone'], ['a'], ['b', 'b']]) {
    expect(() => resolveRules(book({ ...root, conflictsWith }, local), 'port', null)).toThrow()
  }
  const one = { ...root, conflictsWith: ['two'] }
  const two = { ...root, id: 'two', priority: 9 }
  const result = resolveRules(book(one, two), null, null)
  expect(result.conflicts).toHaveLength(1)
  expect(result.effective).toEqual([])
})

it('shows project evidence and refuses to display invalid foreign world data', () => {
  const render = (data: WorldbookData) => renderToStaticMarkup(createElement(RulePanel, { data }))
  const marked = { ...root, conflictStatus: 'unresolved' as const }
  const html = render(book(marked, local))
  expect(html).toContain('规则适用世界')
  expect(html).toContain('规则适用时间线')
  expect(html).toContain('待裁决')
  expect(html).toContain(root.consequences)
  expect(html).not.toContain(local.description)
  const broken = book(root)
  const hidden = render({ ...broken, worlds: [{ ...broken.worlds[0], projectId: 'other', name: '别的项目' }] })
  expect(hidden).toContain('role="alert"')
  expect(hidden).not.toContain('别的项目')
})

it('retains every explicit replacement in the source explanation, without grouping by rule name', () => {
  const first = { ...local, name: '西岸禁航' }
  const second = { ...local, id: 'second', name: '东岸限速' }
  const result = resolveRules(book(first, second, root), 'port', null)
  expect(result.effective).toEqual([first, second])
  expect(result.conflicts).toEqual([])
  const description = result.entries.find(e => e.rule.id === root.id)?.explanation
  expect(description).toContain(first.name)
  expect(description).toContain(second.name)
})
