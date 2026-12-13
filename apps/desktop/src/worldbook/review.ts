import type { LoreFields, LoreProposal, ProposalChange, Versioned, WorldbookData } from './types'

export type Decision = 'confirm' | 'reject' | 'requestReview'

export function findPublished<T extends { id: string }>(before: readonly T[], after: readonly T[], id?: string) {
  const existing = new Set(before.map(record => record.id))
  const added = after.filter(record => !existing.has(record.id) && (id === undefined || record.id === id))
  return added.length === 1 ? added[0].id : undefined
}

function present(value: string) {
  return typeof value === 'string' && !!value.trim() && !/[\p{Cc}\p{Cs}]/u.test(value)
}

function revision(n: number) {
  return Number.isSafeInteger(n) && n > 0
}

function index<T extends Versioned>(rows: readonly T[], project: string) {
  const ids = new Set<string>()
  for (const row of rows) {
    if (row.projectId !== project || !present(row.id) || !revision(row.revision) || ids.has(row.id))
      throw new Error('设定记录的项目、标识或版本无效。')
    ids.add(row.id)
  }
  return ids
}

/** A missing target may leave a stale proposal to dismiss. It must never become a new entity. */
export function validateReview(data: WorldbookData) {
  if (!present(data.projectId) || !present(data.snapshot)) throw new Error('缺少项目快照。')
  const entities = index(data.entities, data.projectId)
  const latest = new Map(data.entities.map(item => [item.id, item.revision]))
  const worlds = index(data.worlds, data.projectId)
  index(data.proposals, data.projectId)
  index(data.history, data.projectId)
  function checkWorld(item: LoreFields) {
    if (item.worldId !== null && !worlds.has(item.worldId)) throw new Error('设定所属世界不在当前项目。')
  }
  data.entities.forEach(checkWorld)
  for (const item of data.proposals) {
    if ((item.stage !== 'proposal' && item.stage !== 'pending') ||
        (item.entityId === null ? item.baseRevision !== null :
          !present(item.entityId) || item.baseRevision === null || !revision(item.baseRevision)))
      throw new Error('提案阶段或原始版本无效。')
    checkWorld(item.fields)
  }
  const versions = new Set<string>()
  for (const item of data.history) {
    const key = JSON.stringify([item.entityId, item.revision])
    if (versions.has(key) || !entities.has(item.entityId) || item.revision > latest.get(item.entityId)!)
      throw new Error('历史版本重复、超出当前版本或缺少原设定。')
    versions.add(key)
    checkWorld(item.fields)
  }
}

export function reviewProblem(data: WorldbookData, proposal: LoreProposal) {
  if (proposal.entityId === null) return ''
  const original = data.entities.find(item => item.id === proposal.entityId)
  if (!original || original.archived) return '原设定已不可用，无法确认此提案。'
  return original.revision === proposal.baseRevision ? '' : '原设定版本已变化，请基于最新版本重新提案。'
}

export function worldLabel(data: WorldbookData, id: string | null) {
  if (id === null) return '项目通用'
  const name = data.worlds.find(w => w.id === id)?.name
  if (!name) return '世界不可用'
  return data.worlds.some(w => w.id !== id && w.name === name) ? name + ' · ' + id : name
}

export function compareLore(data: WorldbookData, from: LoreFields | null, to: LoreFields) {
  const rows: { label: string, before: string, after: string }[] = []
  function add(label: string, before: string, after: string, changed = before !== after) {
    if (changed) rows.push({ label, before, after })
  }
  add('名称', from?.name ?? '', to.name)
  add('分类', from?.entityType ?? '', to.entityType)
  add('归属世界', from ? worldLabel(data, from.worldId) : '', worldLabel(data, to.worldId),
    from?.worldId !== to.worldId)
  add('描述', from?.description ?? '', to.description)
  const attributes = (fields: LoreFields | null) => fields?.attributes.map(a => a.name + ' · ' + a.value).join('\n') ?? ''
  add('属性', attributes(from), attributes(to),
    JSON.stringify(from?.attributes ?? []) !== JSON.stringify(to.attributes))
  const sources = (items: readonly string[]) => items.length < 2 ? items.join('') :
    items.map((value, i) => (i + 1) + '. ' + value).join('\n')
  add('来源', sources(from?.sources ?? []), sources(to.sources),
    JSON.stringify(from?.sources ?? []) !== JSON.stringify(to.sources))
  return rows
}

function transition(proposal: LoreProposal, kind: Decision) {
  if (!['requestReview', 'confirm', 'reject'].includes(kind)) throw new Error('无法识别的提案操作。')
  if (kind === 'confirm' && proposal.stage !== 'pending')
    throw new Error('只有待确认的提案可以转为正式设定。')
  if (kind === 'requestReview' && proposal.stage !== 'proposal')
    throw new Error('这份提案已送交确认。')
}

export function decideProposal(data: WorldbookData, proposalId: string, kind: Decision): ProposalChange {
  validateReview(data)
  const matches = data.proposals.filter(item => item.id === proposalId)
  if (matches.length !== 1) throw new Error('提案已失效或标识重复。')
  const proposal = matches[0]
  transition(proposal, kind)
  const problem = reviewProblem(data, proposal)
  if (problem && kind !== 'reject') throw new Error(problem)
  const { entityId, baseRevision, revision } = proposal
  return { projectId: data.projectId, snapshot: data.snapshot, kind, proposalId, entityId, baseRevision, revision }
}
