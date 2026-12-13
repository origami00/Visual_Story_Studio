import type { SceneBoardData, SceneEdit, SceneFields, SceneReference } from './types'

// Use an allowlist in both directions. The node can also contain fields that
// the inspector has no right to modify, including the structure and identity.
export function sceneFields(source: SceneFields): SceneFields {
  const { title, summary, goal, conflict, outcome, time, place, status, progress } = source
  return {
    title, summary, goal, conflict, outcome, time, place, status, progress,
    characterIds: [...source.characterIds],
    eventIds: [...source.eventIds],
    documentIds: [...source.documentIds],
  }
}

function present(value: string): boolean {
  return typeof value === 'string' && !!value.trim()
}

// Exclude ambiguous choices even when just one of the duplicates is in scope.
// Never let a malformed reference appear as a valid jump target.
export function referenceChoices(board: SceneBoardData) {
  function index(choices: readonly SceneReference[]) {
    const results = new Map<string, string>()
    const seen = new Set<string>()
    for (const { id, name, projectId, workId } of choices) {
      if (seen.has(id)) results.delete(id)
      else if (present(id) && projectId === board.projectId && workId === board.workId) results.set(id, name)
      seen.add(id)
    }
    return results
  }
  return { character: index(board.characters), event: index(board.events), document: index(board.documents) }
}

function invalid(ids: readonly string[], choices: ReadonlyMap<string, string>): boolean {
  return !Array.isArray(ids) || new Set(ids).size !== ids.length || ids.some(id => !choices.has(id))
}

export function draftProblem(board: SceneBoardData, fields: SceneFields, choices = referenceChoices(board)): string {
  const { title, summary, goal, conflict, outcome, time, place, status, progress } = fields
  if (!present(title)) return '请输入场景标题。'
  if (/[\p{Cc}\p{Cs}]/u.test(title)) return '场景标题不能包含换行、控制字符或无效字符。'
  if ([summary, goal, conflict, outcome, time, place].some(value =>
    typeof value !== 'string' || /[\0\p{Cs}]/u.test(value))) return '场景内容包含无效字符。'
  if (!present(status) || board.statuses.filter(item => item.id === status).length !== 1) {
    return '请选择当前作品中的场景状态。'
  }
  if (!Number.isInteger(progress) || progress < 0 || progress > 100) return '进度必须是 0 到 100 的整数。'
  if (invalid(fields.characterIds, choices.character)) return '出场人物重复或已失效，请检查关联。'
  if (invalid(fields.eventIds, choices.event)) return '关联事件重复或已失效，请检查关联。'
  if (invalid(fields.documentIds, choices.document)) return '关联正文重复或已失效，请检查关联。'
  return ''
}

export function editScene(board: SceneBoardData, id: string, fields: SceneFields): SceneEdit {
  if (board.structureOnly) throw new Error('仅有故事骨架，无法修改场景详情。')
  const { projectId, workId, templateId, snapshot } = board
  const matches = board.nodes.filter(candidate => candidate.id === id)
  const node = matches[0]
  if (![projectId, workId, templateId, snapshot, id].every(present) ||
      matches.length !== 1 || !node.isScene || node.workId !== workId || node.templateId !== templateId ||
      !Number.isSafeInteger(node.revision) || node.revision < 1) {
    throw new Error('场景已失效，请刷新场序后重新选择。')
  }
  const problem = draftProblem(board, fields)
  if (problem) throw new Error(problem)
  return {
    kind: 'edit', projectId, workId, templateId, snapshot,
    nodeId: id, revision: node.revision, fields: sceneFields(fields),
  }
}
