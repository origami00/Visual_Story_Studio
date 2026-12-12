import type { LoreEntity, LoreFields, WorldbookData } from './types'

type Filter = {
  query: string
  entityType: string
  worldId: string | null | undefined
  workId: string | null
}

// Match both the target kind and its id. A chapter and a work may use the same id.
function workAliases(data: WorldbookData, workId: string) {
  const key = (type: string, id: string) => JSON.stringify([type, id])
  const targets = new Map<string, string | null>()
  const aliases = new Map<string, string[]>()
  for (const target of data.targets) {
    const k = key(target.type, target.id)
    const owner = target.type === 'work' ? target.id : target.workId
    targets.set(k, targets.has(k) || target.projectId !== data.projectId ? null : owner)
  }
  for (const use of data.usages) {
    if (use.projectId !== data.projectId || targets.get(key(use.targetType, use.targetId)) !== workId) continue
    const names = aliases.get(use.loreEntityId) ?? []
    names.push(use.alias)
    aliases.set(use.loreEntityId, names)
  }
  return aliases
}

function fold(value: string) {
  return value.normalize('NFKC').toLowerCase()
}

export function worldNames(data: WorldbookData) {
  const names = new Map<string, string | undefined>()
  for (const world of data.worlds) {
    names.set(world.id, names.has(world.id) || world.projectId !== data.projectId ? undefined : world.name)
  }
  return names
}

export function searchLore(data: WorldbookData, filter: Filter): LoreEntity[] {
  const { entityType, worldId } = filter
  const worlds = worldNames(data)
  const terms = fold(filter.query).split(/\s+/u).filter(Boolean)
  const aliases = filter.workId === null ? null : workAliases(data, filter.workId)
  return data.entities.filter(entity => {
    if (entity.projectId !== data.projectId || (aliases && !aliases.has(entity.id))) return false
    if (entityType && entity.entityType !== entityType) return false
    if (worldId !== undefined && entity.worldId !== null && entity.worldId !== worldId) return false
    const world = entity.worldId === null ? '项目通用' : worlds.get(entity.worldId)
    if (!world) return false
    if (!terms.length) return true
    const text = fold([entity.name, entity.entityType, entity.description, world,
      ...entity.attributes.flatMap(a => [a.name, a.value]), ...entity.sources, ...(aliases?.get(entity.id) ?? [])
    ].join('\n'))
    return terms.every(term => text.includes(term))
  })
}

export function loreFields(item: LoreFields): LoreFields {
  const { name, description, entityType, worldId, attributes, sources } = item
  return { name, description, entityType, worldId, attributes: attributes.map(({ name, value }) => ({ name, value })),
    sources: [...sources] }
}

function label(value: string) {
  return typeof value === 'string' && !!value.trim() && !/[\p{Cc}\p{Cs}]/u.test(value)
}

function content(value: string) {
  return typeof value === 'string' && !/[\0\p{Cs}]/u.test(value)
}

export function validateLore(data: WorldbookData, fields: LoreFields, names = worldNames(data)): void {
  if (!label(fields.name)) throw new Error('请填写有效的设定名称。')
  if (!label(fields.entityType)) throw new Error('请选择或填写设定分类。')
  if (fields.worldId !== null && (!label(fields.worldId) || !names.get(fields.worldId)))
    throw new Error('归属世界不存在或已失效，请重新选择。')
  if (!content(fields.description)) throw new Error('设定描述包含无效字符。')
  const keys = new Set<string>()
  for (const [i, field] of fields.attributes.entries()) {
    if (!label(field.name)) throw new Error(`请填写第 ${i + 1} 条属性的名称。`)
    const key = field.name.trim()
    if (keys.has(key)) throw new Error(`第 ${i + 1} 条属性的名称重复。`)
    keys.add(key)
    if (!content(field.value)) throw new Error(`第 ${i + 1} 条属性的值包含无效字符。`)
  }
  const sources = new Set<string>()
  for (const [i, source] of fields.sources.entries()) {
    if (!content(source) || !source.trim()) throw new Error(`请填写第 ${i + 1} 条来源，或移除该行。`)
    const key = source.trim()
    if (sources.has(key)) throw new Error(`第 ${i + 1} 条来源重复。`)
    sources.add(key)
  }
}
