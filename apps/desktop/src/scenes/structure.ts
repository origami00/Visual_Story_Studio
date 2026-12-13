import { orderScenes } from './order'
import { validateChapterLinks } from './catalog'
import type { ChapterLink, SceneBoardData, SceneMove, SceneNode } from './types'

// Structural subset of P0-06-STRUCTURE. A history snapshot may only be used for display.
export interface StoryStructure {
  workId: string
  revision: number
  documentId: string
  documentRevision: number
  templateId: string | null
  templates: readonly {
    id: string
    levels: readonly { id: string, index: number, allowChildren: boolean }[]
  }[]
  nodes: readonly {
    id: string, parentId: string | null, levelId: string, order: number, archived: boolean,
    revision: number, title: string, summary: string
  }[]
  links: readonly ChapterLink[]
}

/** Use a host-selected level, never a level name, terminal flag, chapter or body block as a scene id. */
export function fromStructure(projectId: string, view: StoryStructure, levelId: string,
  documentIds: ReadonlySet<string> = new Set([view.documentId])): SceneBoardData {
  const { workId, templateId, revision, documentRevision, documentId } = view
  if (![revision, documentRevision].every(n => Number.isSafeInteger(n) && n > 0) || !documentId.trim())
    throw new Error('故事结构的版本信息不完整。')
  const templates = view.templates.filter(t => t.id === templateId)
  if (!templateId || templates.length !== 1) throw new Error('请选择当前作品的故事模板。')
  const levels = new Map(templates[0].levels.map(l => [l.id, l]))
  if (!levels.has(levelId) || levels.size !== templates[0].levels.length)
    throw new Error('请选择模板中有效的场景层级。')
  const byId = new Map(view.nodes.map(n => [n.id, n]))
  if (byId.size !== view.nodes.length) throw new Error('故事节点标识重复。')
  const nodes: SceneNode[] = []
  for (const node of view.nodes) {
    if (node.archived) continue
    const level = levels.get(node.levelId)
    const parent = node.parentId === null ? null : byId.get(node.parentId)
    const upper = parent && levels.get(parent.levelId)
    if (!level || (node.parentId === null ? level.index !== 1 :
        !upper?.allowChildren || parent?.archived || level.index !== upper.index + 1))
      throw new Error('故事层级不连续或上级已归档。')
    nodes.push({
      id: node.id, workId, templateId, parentId: node.parentId, revision: node.revision,
      levelId: node.levelId, isScene: node.levelId === levelId, sortOrder: node.order,
      title: node.title, summary: node.summary,
      status: 'structure', progress: 0, time: '', place: '', goal: '', conflict: '', outcome: '',
      characterIds: [], eventIds: [], documentIds: [],
    })
  }
  validateChapterLinks(view.links)
  const chapterLinks = view.links.filter(link => {
    const target = byId.get(link.nodeId)
    if (!target || !documentIds.has(link.documentId)) throw new Error('章节关联与当前故事不符。')
    return !target.archived && target.levelId === levelId
  })
  const board: SceneBoardData = {
    projectId, workId, templateId, snapshot: JSON.stringify([revision, documentId, documentRevision, levelId]),
    structureOnly: true, nodes, chapterLinks, statuses: [{ id: 'structure', name: '仅骨架' }],
    characters: [], events: [], documents: [], clues: [],
  }
  orderScenes(board)
  return board
}

/** Convert against the latest live view. The caller supplies the native command id and handles retries. */
export function toStructureMove(projectId: string, view: StoryStructure, levelId: string, change: SceneMove,
  documentIds?: ReadonlySet<string>) {
  const board = fromStructure(projectId, view, levelId, documentIds)
  if (change.kind !== 'move' || change.projectId !== projectId || change.workId !== board.workId ||
      change.templateId !== board.templateId || change.snapshot !== board.snapshot)
    throw new Error('作品或章节版本已变化，请重新查看场序。')
  const siblings = board.nodes.filter(n => n.parentId === change.parentId).sort((a, b) => a.sortOrder - b.sortOrder)
  const { expected, orderedIds, nodeId, parentId } = change
  if (expected.length !== siblings.length || siblings.some((n, i) =>
    n.id !== expected[i].id || n.sortOrder !== expected[i].sortOrder || n.revision !== expected[i].revision))
    throw new Error('同级节点已变化，无法应用原来的移动。')
  const from = siblings.findIndex(n => n.id === nodeId && n.isScene)
  const index = orderedIds.indexOf(nodeId)
  const check = siblings.map(n => n.id)
  if (from < 0 || index < 0 || index === from || check.length !== orderedIds.length)
    throw new Error('场景移动位置无效。')
  check.splice(from, 1)
  check.splice(index, 0, nodeId)
  if (check.some((id, i) => id !== orderedIds[i]))
    throw new Error('一次移动不能同时重排其他节点。')
  return { workId: view.workId, expectedRevision: view.revision,
    action: { kind: 'move' as const, nodeId, parentId, index } }
}
