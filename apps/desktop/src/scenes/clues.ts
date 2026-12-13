import type { ClueChange, SceneBoardData, SceneNode } from './types'

export function validClueText(text: string) {
  return typeof text === 'string' && !!text.trim() && !/[\0\p{Cs}]/u.test(text)
}

function sceneIndex(board: SceneBoardData) {
  const nodes = new Map(board.nodes.map(node => [node.id, node]))
  const archived = new Map(board.archivedScenes?.map(node=>[node.id,node]))
  if (nodes.size !== board.nodes.length ||
      archived.size !== (board.archivedScenes?.length??0) || [...archived].some(([id,n])=>nodes.has(id)||!id.trim()||!n.title.trim()||!Number.isSafeInteger(n.revision)||n.revision<1) ||
      ![board.projectId, board.workId, board.templateId, board.snapshot].every(id => typeof id === 'string' && id.trim()))
    throw new Error('场景标识重复或线索所属的快照不完整。')
  return (id: string, allowArchived=false): Pick<SceneNode,'id'|'revision'> => {
    const old=allowArchived&&archived.get(id)
    if (old) return old
    const node = nodes.get(id)
    if (!node?.isScene || typeof id !== 'string' || !id.trim() ||
        !Number.isSafeInteger(node.revision) || node.revision < 1 ||
        node.workId !== board.workId || node.templateId !== board.templateId) {
      throw new Error('线索指向的场景不在当前作品中，请刷新场序。')
    }
    return node
  }
}

function checkedScenes(board: SceneBoardData) {
  const scene = sceneIndex(board)
  const ids = new Set<string>()
  for (const clue of board.clues) {
    if (clue.workId !== board.workId || typeof clue.id !== 'string' || !clue.id.trim() || ids.has(clue.id)) {
      throw new Error('线索标识缺失、重复或不属于当前作品。')
    }
    if (!validClueText(clue.text)) throw new Error('线索内容为空或含无效字符。')
    ids.add(clue.id)
    scene(clue.sourceId)
    if (clue.targetId === clue.sourceId) throw new Error('伏笔与回收不能在同一场。')
    if (clue.targetId !== null) scene(clue.targetId,true)
  }
  return scene
}

export function validateClues(board: SceneBoardData): void {
  checkedScenes(board)
}

export type ClueRequest =
  | { kind: 'addClue', nodeId: string, text: string }
  | { kind: 'resolveClue', clueId: string, targetId: string }
  | { kind: 'reopenClue', clueId: string }

// One relation may cover multiple notes. Identify this note, never delete a pair of endpoints.
export function clueCommand(board: SceneBoardData, request: ClueRequest): ClueChange {
  if (board.structureOnly) throw new Error('仅有故事骨架，无法修改线索。')
  const scene = checkedScenes(board)
  const { projectId, workId, templateId, snapshot } = board
  const scope = { projectId, workId, templateId, snapshot }
  if (request.kind === 'addClue') {
    if (!validClueText(request.text)) throw new Error('请输入有效的线索内容。')
    const node = scene(request.nodeId)
    return { ...scope, kind: request.kind, nodeId: node.id, revision: node.revision, text: request.text }
  }

  const clue = board.clues.find(item => item.id === request.clueId)
  if (!clue) throw new Error('线索已不存在，请刷新后重试。')
  const node = scene(clue.sourceId)
  if (request.kind === 'resolveClue' && clue.targetId !== null) throw new Error('这条线索已回收。')
  const targetId = request.kind === 'resolveClue' ? request.targetId : clue.targetId
  if (targetId === null) throw new Error('这条线索尚未回收。')
  if (targetId === node.id) throw new Error('伏笔与回收不能在同一场。')
  return {
    ...scope, kind: request.kind, nodeId: node.id, revision: node.revision,
    clueId: clue.id, targetId, targetRevision: scene(targetId,request.kind==='reopenClue').revision,
  }
}
