import type { SceneBoardData, SceneNode, SceneReference } from './types'

function choices(items: readonly SceneReference[], board: SceneBoardData) {
  const names = new Map<string, string>()
  for (const item of items) {
    if (item.projectId !== board.projectId || item.workId !== board.workId)
      throw new Error('关联项不属于当前项目和作品。')
    if (!item.id.trim() || !item.name.trim() || names.has(item.id))
      throw new Error('关联项缺少名称、标识或标识重复。')
    names.set(item.id, item.name)
  }
  return names
}

function linked(ids: readonly string[], names: Map<string, string>) {
  if (new Set(ids).size !== ids.length || ids.some(id => !names.has(id)))
    throw new Error('场景包含重复或已失效的关联。请重新读取作品。')
  return ids.map(id => names.get(id)!)
}

function normalize(text: string) {
  return text.normalize('NFKC').toLowerCase()
}

/** Search a read model only. Never fold case, punctuation or whitespace in the author's fields. */
export function indexScenes(board: SceneBoardData) {
  if (![board.projectId, board.workId, board.templateId, board.snapshot].every(id => id.trim()))
    throw new Error('场景快照缺少有效的作品或版本信息。')
  const characters = choices(board.characters, board)
  const events = choices(board.events, board)
  const documents = choices(board.documents, board)
  const states = new Map(board.statuses.map(s => [s.id, s.name]))
  if (states.size !== board.statuses.length || board.statuses.some(s => !s.id.trim() || !s.name.trim()))
    throw new Error('场景状态的标识重复或名称为空。')
  const titles = new Map(board.nodes.map(n => [n.id, n.title]))
  const entries = new Map<string, string>()
  for (const node of board.nodes) {
    if (!node.isScene) continue
    if (!states.has(node.status)) throw new Error('无法识别场景状态。请重新读取作品。')
    if (!Number.isInteger(node.progress) || node.progress < 0 || node.progress > 100)
      throw new Error('场景进度应为 0 到 100 的整数。')
    const fields = [node.title, node.summary, node.time, node.place, node.goal, node.conflict, node.outcome,
      node.parentId ? titles.get(node.parentId) : '', ...linked(node.characterIds, characters),
      ...linked(node.eventIds, events), ...linked(node.documentIds, documents)]
    entries.set(node.id, normalize(fields.join('\n')))
  }
  return {
    filter(order: readonly SceneNode[], text: string, status: string) {
      const query = normalize(text.trim())
      if (!query && !status) return order
      return order.filter(node => (!status || node.status === status) &&
        (!query || entries.get(node.id)?.includes(query)))
    },
  }
}
