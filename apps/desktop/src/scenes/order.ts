import type { SceneBoardData, SceneMove, SceneNode } from './types'

function present(value: unknown) {
  return typeof value === 'string' && value.trim().length > 0
}

function indexTree(board: SceneBoardData) {
  if (!board || ![board.projectId, board.workId, board.templateId, board.snapshot].every(present)
      || !Array.isArray(board.nodes)) {
    throw new Error('场序数据不完整，请重新载入作品。')
  }
  const byId = new Map<string, SceneNode>()
  const children = new Map<string | null, SceneNode[]>()
  for (const node of board.nodes) {
    if (!node || !present(node.id) || !present(node.levelId) || typeof node.isScene !== 'boolean'
        || (node.parentId !== null && !present(node.parentId))) {
      throw new Error('故事节点标识或层级无效。')
    }
    if (node.workId !== board.workId || node.templateId !== board.templateId) {
      throw new Error('场序包含其他作品或模板的节点。')
    }
    if (byId.has(node.id)) throw new Error('故事节点标识重复。')
    if (!Number.isSafeInteger(node.sortOrder) || !Number.isSafeInteger(node.revision) || node.revision < 1) {
      throw new Error('故事节点的排序或修订号无效。')
    }
    byId.set(node.id, node)
    const siblings = children.get(node.parentId)
    if (siblings) siblings.push(node)
    else children.set(node.parentId, [node])
  }
  for (const [parentId, siblings] of children) {
    if (parentId !== null && !byId.has(parentId)) throw new Error('故事节点缺失上级，无法确定场序。')
    siblings.sort((a, b) => a.sortOrder - b.sortOrder)
    for (let i = 1; i < siblings.length; i++) {
      if (siblings[i - 1].sortOrder === siblings[i].sortOrder) throw new Error('同级故事节点排序重复。')
    }
  }

  // Visit parents before their children without recursion or materialising each ancestor path.
  const scenes: SceneNode[] = []
  const stack = (children.get(null) ?? []).slice().reverse()
  let visited = 0
  while (stack.length) {
    visited++
    const current = stack.pop()!
    if (current.isScene) scenes.push(current)
    const group = children.get(current.id)
    if (group) {
      for (let i = group.length - 1; i >= 0; i--) stack.push(group[i])
    }
  }
  // Each id is unique and each parent exists. Only cycles can keep a subtree unreachable.
  if (visited !== byId.size) throw new Error('故事节点存在循环，无法确定场序。')
  return { byId, children, scenes }
}

export function orderScenes(board: SceneBoardData): SceneNode[] {
  return indexTree(board).scenes
}

export function moveScene(
  board: SceneBoardData, id: string, targetId: string, side: 'before' | 'after',
): SceneMove | null {
  const { byId, children } = indexTree(board)
  const source = byId.get(id)
  const target = byId.get(targetId)
  if (!source?.isScene || !target?.isScene) throw new Error('请选择当前作品中的有效场景。')
  if (source.parentId !== target.parentId) throw new Error('只能移动同一上级下的场景。')
  if (side !== 'before' && side !== 'after') throw new Error('场景移动方向无效。')
  if (id === targetId) return null

  // Move within scene slots only. Other StoryNodes keep their exact positions.
  const siblings = children.get(source.parentId)!
  const sceneIds = siblings.filter(node => node.isScene).map(node => node.id)
  const from = sceneIds.indexOf(id)
  sceneIds.splice(from, 1)
  const to = sceneIds.indexOf(targetId) + (side === 'after' ? 1 : 0)
  if (from === to) return null
  sceneIds.splice(to, 0, id)

  let slot = 0
  const { projectId, workId, templateId, snapshot } = board
  return {
    kind: 'move', projectId, workId, templateId, snapshot, nodeId: id, parentId: source.parentId,
    expected: siblings.map(({ id, sortOrder, revision }) => ({ id, sortOrder, revision })),
    orderedIds: siblings.map(node => node.isScene ? sceneIds[slot++] : node.id),
  }
}
