import type { LinkChange, RecordKey, TargetType, WorldbookData } from './types'

export const targetNames: Record<TargetType, string> = {
  work: '作品', storyNode: '故事节点', storyEvent: '事件', character: '人物', document: '文档',
}

// A target ID is only meaningful inside the corresponding typed, host-verified directory.
export function targetKey(type: TargetType, id: string) {
  return JSON.stringify([type, id])
}

function named(text: string) {
  return typeof text === 'string' && !!text.trim() && !/[\p{Cc}\p{Cs}]/u.test(text)
}

function validText(text: string) {
  return typeof text === 'string' && !/[\0\p{Cs}]/u.test(text)
}

function directory<T extends RecordKey>(
  rows: readonly T[], projectId: string, key: (row: T) => string = row => row.id,
) {
  const result = new Map<string, T>()
  for (const row of rows) {
    if (row.projectId !== projectId) throw new Error('关联项不属于当前项目。')
    const id = key(row)
    if (!named(row.id) || result.has(id)) throw new Error('关联项标识为空或重复。')
    result.set(id, row)
  }
  return result
}

export function indexLinks(data: WorldbookData) {
  const { projectId } = data
  if (!named(projectId) || !named(data.snapshot)) throw new Error('缺少有效的项目快照。')
  const worlds = directory(data.worlds, projectId)
  const entities = directory(data.entities, projectId)
  for (const entity of entities.values()) {
    if (!named(entity.name) || !Number.isSafeInteger(entity.revision) || entity.revision < 1 ||
        (entity.worldId !== null && !worlds.has(entity.worldId))) throw new Error('设定名称、修订号或所属世界无效。')
  }
  for (const edge of directory(data.relations, projectId).values()) {
    if (!entities.has(edge.sourceEntityId) || !entities.has(edge.targetEntityId) ||
        edge.sourceEntityId === edge.targetEntityId || !named(edge.relationType) || !validText(edge.description))
      throw new Error('设定关系的端点或内容无效。')
  }
  const targets = directory(data.targets, projectId, row => targetKey(row.type, row.id))
  for (const target of targets.values()) {
    if (typeof target.type !== 'string' || !Object.hasOwn(targetNames, target.type) || !named(target.name))
      throw new Error('引用目标类型或名称无效。')
    if (target.worldId !== null && !worlds.has(target.worldId)) throw new Error('引用目标所属世界无效。')
    if ((target.type === 'document' || target.type === 'storyNode') && target.workId === null)
      throw new Error('文档与故事节点必须属于明确的作品。')
    if (target.workId !== null && (target.type === 'work' ? target.workId !== target.id :
      !targets.has(targetKey('work', target.workId)))) throw new Error('引用目标所属作品无效。')
  }
  for (const use of directory(data.usages, projectId).values()) {
    if (!entities.has(use.loreEntityId) || !targets.has(targetKey(use.targetType, use.targetId)))
      throw new Error('引用的设定或目标已失效。')
    if (!named(use.usageRole) || !validText(use.contextNote) || !validText(use.alias))
      throw new Error('引用信息无效。')
  }
  return { entities, worlds, targets }
}

export function validateLinks(data: WorldbookData): void {
  indexLinks(data)
}

export type LinkDraft =
  | { kind: 'relate', targetEntityId: string, relationType: string, description: string }
  | { kind: 'use', targetType: TargetType, targetId: string, usageRole: string, alias: string, contextNote: string }

export function linkCommand(data: WorldbookData, entityId: string, draft: LinkDraft): LinkChange {
  const { entities, targets } = indexLinks(data)
  const source = entities.get(entityId)
  if (!source || source.archived) throw new Error('当前设定已失效。')
  const base = { projectId: data.projectId, snapshot: data.snapshot, entityId, revision: source.revision }
  if (draft.kind === 'relate') {
    const { targetEntityId, relationType, description } = draft
    const target = entities.get(targetEntityId)
    if (!target || target.archived || targetEntityId === entityId) throw new Error('请选择另一条已确认的设定。')
    if (!named(relationType) || !validText(description)) throw new Error('请填写有效的关系类型和说明。')
    return { ...base, kind: 'relate', targetEntityId, targetRevision: target.revision, relationType, description }
  }
  if (draft.kind !== 'use') throw new Error('未知的关联操作。')
  const { targetType, targetId, usageRole, alias, contextNote } = draft
  const target = targets.get(targetKey(targetType, targetId))
  if (!target || target.archived) throw new Error('请从当前项目选择有效的引用目标。')
  if (!named(usageRole) || (alias !== '' && !named(alias)) || !validText(contextNote))
    throw new Error('请核对使用角色、作品内称谓和引用说明。')
  return { ...base, kind: 'use', targetType, targetId, usageRole, alias, contextNote }
}
