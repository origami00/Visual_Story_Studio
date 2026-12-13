import type { World, WorldbookData, WorldChange, WorldFields } from './types'

export const worldTypes: Record<WorldFields['worldType'], string> = {
  main: '主世界', parallel: '平行世界', alternate: '架空世界', pocket: '口袋世界', custom: '自定义',
}

export interface WorldRow { world: World, depth: number }

function present(value: string) {
  return typeof value === 'string' && !!value.trim() && !/[\p{Cc}\p{Cs}]/u.test(value)
}

function validText(value: string) {
  return typeof value === 'string' && !/[\0\p{Cs}]/u.test(value)
}

function checkFields(fields: WorldFields) {
  if (!present(fields.name)) throw new Error('请输入有效的世界名称。')
  if (!validText(fields.description)) throw new Error('世界简介含有无效字符。')
  if (typeof fields.worldType !== 'string' || !Object.hasOwn(worldTypes, fields.worldType))
    throw new Error('请选择有效的世界类型。')
}

// A project can have several roots. Sibling order comes from the host.
export function worldRows(projectId: string, worlds: readonly World[]): WorldRow[] {
  if (!present(projectId)) throw new Error('世界档案缺少项目标识。')
  const ids = new Set<string>()
  const children = new Map<string | null, World[]>()
  for (const world of worlds) {
    if (world.projectId !== projectId || !present(world.id) || ids.has(world.id))
      throw new Error('世界归属有误或标识重复。')
    if (!Number.isSafeInteger(world.revision) || world.revision < 1) throw new Error('世界修订号无效。')
    checkFields(world)
    ids.add(world.id)
    const group = children.get(world.parentWorldId) ?? []
    group.push(world)
    children.set(world.parentWorldId, group)
  }
  for (const parentId of children.keys()) {
    if (parentId !== null && !ids.has(parentId)) throw new Error('上级世界不在当前项目中。')
  }
  const rows: WorldRow[] = []
  const stack: WorldRow[] = []
  function push(parentId: string | null, depth: number) {
    const group = children.get(parentId)
    if (group) for (let i = group.length - 1; i >= 0; i--) stack.push({ world: group[i], depth })
  }
  push(null, 0)
  while (stack.length) {
    const row = stack.pop()!
    rows.push(row)
    push(row.world.id, row.depth + 1)
  }
  if (rows.length !== worlds.length) throw new Error('世界层级存在循环。')
  return rows
}

export function checkedWorldRows(data: WorldbookData) {
  if (!present(data.snapshot)) throw new Error('世界档案缺少有效的快照。')
  const rows = worldRows(data.projectId, data.worlds)
  const ids = new Set(rows.map(row => row.world.id))
  const seen = new Set<string>()
  for (const calendar of data.calendars) {
    if (calendar.projectId !== data.projectId || !present(calendar.id) || seen.has(calendar.id) ||
        (calendar.worldId !== null && !ids.has(calendar.worldId)))
      throw new Error('历法标识重复或所属世界不在当前项目中。')
    if (!present(calendar.name) || !validText(calendar.epoch) || !validText(calendar.units) ||
        (calendar.conversion !== null && !validText(calendar.conversion)))
      throw new Error('历法资料无效。')
    seen.add(calendar.id)
  }
  return rows
}

export function validateWorlds(data: WorldbookData): void {
  checkedWorldRows(data)
}

// A pre-order subtree is contiguous, including all its descendants.
export function parentChoices(rows: readonly WorldRow[], id: string | null) {
  if (id === null) return rows
  const start = rows.findIndex(row => row.world.id === id)
  if (start < 0) throw new Error('当前世界已不可用，请刷新世界档案。')
  let end = start + 1
  while (end < rows.length && rows[end].depth > rows[start].depth) end++
  return [...rows.slice(0, start), ...rows.slice(end)]
}

export function saveWorld(data: WorldbookData, id: string | null, fields: WorldFields): WorldChange {
  const rows = checkedWorldRows(data)
  const options = parentChoices(rows, id)
  checkFields(fields)
  const { name, description, worldType, parentWorldId } = fields
  if (parentWorldId !== null && !options.some(row => row.world.id === parentWorldId && !row.world.archived))
    throw new Error('上级世界必须在当前项目中，且不能是自身或下级世界。')
  const source = data.worlds.find(world => world.id === id)
  if (source?.archived) throw new Error('世界已归档。')
  return {
    kind: 'saveWorld', projectId: data.projectId, snapshot: data.snapshot,
    worldId: id, revision: source?.revision ?? null,
    fields: { name, description, worldType, parentWorldId },
  }
}
