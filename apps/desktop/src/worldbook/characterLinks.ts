import { indexLinks, targetKey } from './links'
import type { WorldbookData } from './types'

/** Project a typed LoreUsageLink into the read-only reference list in the character workspace. */
export function characterLoreReferences(book: WorldbookData) {
  const { entities, targets } = indexLinks(book)
  return book.usages.filter(use => use.targetType === 'character').map(use => {
    const target = targets.get(targetKey('character', use.targetId))!
    if (target.workId !== null || target.worldId !== null)
      throw new Error('请重新读取项目级人物及其设定引用。')
    const entity = entities.get(use.loreEntityId)!
    return {
      projectId: book.projectId, id: use.id, characterId: target.id, type: 'lore' as const,
      targetId: entity.id, workId: null, label: entity.name, archived: !!entity.archived,
      context: [use.usageRole, use.alias, use.contextNote].filter(Boolean).join(' · '),
    }
  })
}
