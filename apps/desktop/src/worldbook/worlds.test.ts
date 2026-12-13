import { expect, it } from 'vitest'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { WorldPanel } from './WorldPanel'
import type { CalendarView, WorldbookData } from './types'
import { parentChoices, saveWorld, validateWorlds, worldRows } from './worlds'

const world = (id: string, parentWorldId: string | null = null) => ({
  id, projectId: 'project', parentWorldId, revision: 2,
  name: '同名世界', worldType: 'parallel' as const, description: '',
})

it('uses parent identity even with duplicate names and a child returned before its parent', () => {
  const list = [world('station', 'east'), world('east', 'root'), world('root'), world('west', 'root')]
  const rows = worldRows('project', list)
  expect(rows.map(row => [row.world.id, row.depth])).toEqual([
    ['root', 0], ['east', 1], ['station', 2], ['west', 1],
  ])
  expect(list.map(item => item.id)).toEqual(['station', 'east', 'root', 'west'])
})

const calendar: CalendarView = {
  id: 'lunar', projectId: 'project', worldId: 'east', name: '河口历', epoch: '星陨日',
  units: '十二潮为一岁', conversion: null,
}
const data: WorldbookData = {
  projectId: 'project', snapshot: 'v5',
  worlds: [world('root'), world('east', 'root'), world('west', 'root'), world('station', 'east')],
  calendars: [calendar], timelines: [], entities: [], relations: [], targets: [], usages: [],
  rules: [], proposals: [], history: [],
}

it('rejects detached cycles, missing parents, duplicate identities and invalid revisions', () => {
  for (const worlds of [
    [world('east', 'west'), world('west', 'east'), world('safe')],
    [world('east', 'east')], [world('east', 'lost')], [world('east'), world('east')],
    [{ ...world('east'), revision: 0 }], [{ ...world('east'), projectId: 'elsewhere' }],
  ]) expect(() => validateWorlds({ ...data, worlds })).toThrow(/世界|项目/)
  expect(() => validateWorlds({ ...data, snapshot: '' })).toThrow(/快照/)
})

it('checks project and world identity on every calendar without requiring a conversion', () => {
  expect(() => validateWorlds(data)).not.toThrow()
  expect(() => validateWorlds({ ...data, calendars: [{ ...calendar, worldId: null }] })).not.toThrow()
  for (const calendars of [[calendar, calendar], [{ ...calendar, worldId: 'gone' }],
    [{ ...calendar, projectId: 'other' }]]) {
    expect(() => validateWorlds({ ...data, calendars })).toThrow(/历法/)
  }
})

it('traverses a deeply nested project without recursion', () => {
  const chain = Array.from({ length: 10001 }, (_, i) => world(String(i), i ? String(i - 1) : null))
  expect(worldRows('project', chain).at(-1)?.depth).toBe(10000)
})

const fields = { name: '同名世界', description: '第一幕\r\n\r\n𠮷', worldType: 'custom' as const, parentWorldId: 'west' }

it('lets the host assign identity and only submits editable fields, scope and the current revision', () => {
  const input = { ...fields, id: 'fake', projectId: 'other', revision: 300, timeRules: 'unrelated' }
  expect(saveWorld(data, null, input)).toEqual({
    kind: 'saveWorld', worldId: null, revision: null, fields, projectId: 'project', snapshot: 'v5',
  })
  expect(saveWorld(data, 'east', input)).toEqual({
    kind: 'saveWorld', worldId: 'east', revision: 2, fields, projectId: 'project', snapshot: 'v5',
  })
  expect(data.worlds[1].parentWorldId).toBe('root')
  expect(saveWorld(data, 'station', { ...fields, parentWorldId: null }).fields.parentWorldId).toBeNull()
})

it('excludes the whole subtree from the parent menu and refuses a forged cycle on submit', () => {
  const rows = worldRows(data.projectId, data.worlds)
  expect(parentChoices(rows, 'east').map(row => row.world.id)).toEqual(['root', 'west'])
  expect(parentChoices(rows, null)).toHaveLength(4)
  for (const parentWorldId of ['east', 'station', 'gone', '']) {
    expect(() => saveWorld(data, 'east', { ...fields, parentWorldId })).toThrow(/上级世界/)
  }
  expect(() => saveWorld(data, 'root', { ...fields, parentWorldId: 'station' })).toThrow(/上级世界/)
  expect(() => saveWorld(data, null, { ...fields, parentWorldId: 'missing' })).toThrow()
  expect(() => saveWorld(data, 'gone', fields)).toThrow()
})

it('refuses invalid input without enforcing invented title uniqueness or content limits', () => {
  for (const name of ['　 ', '\n换行', '\ud800']) expect(() => saveWorld(data, null, { ...fields, name })).toThrow()
  expect(() => saveWorld(data, null, { ...fields, description: '\0' })).toThrow()
  expect(() => saveWorld(data, null, { ...fields, worldType: 'constructor' as never })).toThrow()
})

function render(view: WorldbookData, readOnly = false) {
  return renderToStaticMarkup(createElement(WorldPanel, {
    data: view, disabled: false, readOnly, onDirtyChange() {}, onSubmit() {},
  }))
}

it('shows project calendars and only those scoped to the selected world, without guessed conversions', () => {
  const shared = { ...calendar, id: 'shared', worldId: null, name: '通行纪年' }
  const local = { ...calendar, id: 'local', worldId: 'root', name: '潮汐历', conversion: '按档案原文' }
  const markup = render({ ...data, calendars: [shared, local, calendar] })
  expect(markup).toContain('通行纪年')
  expect(markup).toContain('潮汐历')
  expect(markup).toContain('按档案原文')
  expect(markup).toContain('未提供换算规则')
  expect(markup).not.toContain('河口历')
  expect(markup).toContain('编辑世界')
})

it('allows a first world in an empty project and hides editing actions for readers', () => {
  expect(render({ ...data, worlds: [], calendars: [] })).toContain('新建世界')
  const readOnly = render(data, true)
  expect(readOnly).toContain('同名世界')
  expect(readOnly).not.toMatch(/新建世界|编辑世界/)
})
