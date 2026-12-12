import type { RecordKey, SettingRule, WorldbookData } from './types'

const depth = { project: 0, world: 1, timeline: 2 }

export interface RuleEntry {
  rule: SettingRule
  chain: SettingRule[]
  state: 'active' | 'overridden' | 'disabled' | 'directive' | 'conflict' | 'inactive'
  explanation: string
}

export interface RuleConflict {
  ruleIds: string[]
  status: 'unresolved' | 'conflicted'
  reason: string
}

function present(value: string) {
  return typeof value === 'string' && !!value.trim()
}

function index<T extends RecordKey>(items: readonly T[], projectId: string) {
  const result = new Map<string, T>()
  for (const item of items) {
    if (!present(item.id) || item.projectId !== projectId || result.has(item.id))
      throw new Error('规则或作用域标识重复、缺失或不属于当前项目。')
    result.set(item.id, item)
  }
  return result
}

function validate(data: WorldbookData, worldId: string | null, timelineId: string | null) {
  if (!present(data.projectId)) throw new Error('当前项目标识无效。')
  const worlds = index(data.worlds, data.projectId)
  const timelines = index(data.timelines, data.projectId)
  const rules = index(data.rules, data.projectId)
  if (data.timelines.some(t => !worlds.has(t.worldId)) || (worldId !== null && !worlds.has(worldId)) ||
      (timelineId !== null && timelines.get(timelineId)?.worldId !== worldId))
    throw new Error('所选世界或时间线不属于当前范围。')

  for (const r of rules.values()) {
    const project = r.ruleScope === 'project' && r.worldId === null && r.timelineId === null
    const world = r.ruleScope === 'world' && r.worldId && worlds.has(r.worldId) && r.timelineId === null
    const line = r.ruleScope === 'timeline' && r.timelineId && timelines.has(r.timelineId) && r.worldId === null
    if (!project && !world && !line) throw new Error('规则的作用域与目标不一致。')
    if (!present(r.ruleSetId) || !present(r.name) || !Number.isSafeInteger(r.priority) ||
        !Number.isSafeInteger(r.revision) || r.revision < 1 ||
        !['inherit', 'extend', 'override', 'disable'].includes(r.inheritanceMode))
      throw new Error('规则的名称、规则集、优先级、版本或继承方式无效。')
    if (!['clear', 'unresolved', 'conflicted', 'resolved'].includes(r.conflictStatus) ||
        !Array.isArray(r.conflictsWith) || new Set(r.conflictsWith).size !== r.conflictsWith.length ||
        r.conflictsWith.some(id => id === r.id || !rules.has(id)))
      throw new Error('规则的冲突状态或关联标识无效。')
    if (r.supersedesRuleId === null && r.inheritanceMode === 'inherit') continue
    const source = r.supersedesRuleId && rules.get(r.supersedesRuleId)
    // A strictly shallower ancestor also rules out cycles without recursion.
    if (!source || depth[source.ruleScope] >= depth[r.ruleScope] ||
        (source.ruleScope === 'world' && (!r.timelineId || source.worldId !== timelines.get(r.timelineId)?.worldId)))
      throw new Error('来源规则缺失、循环或不属于当前作用域的上级。')
  }
}

function order(a: SettingRule, b: SettingRule) {
  if (a.ruleScope !== b.ruleScope) return depth[a.ruleScope] - depth[b.ruleScope]
  if (a.ruleSetId !== b.ruleSetId) return a.ruleSetId < b.ruleSetId ? -1 : 1
  return b.priority - a.priority || (a.id === b.id ? 0 : a.id < b.id ? -1 : 1)
}

// Evidence comes from the host. A matching name or priority is never evidence by itself.
function conflictsIn(rules: SettingRule[]) {
  const visible = new Map(rules.map(r => [r.id, r]))
  const pairs = new Map<string, RuleConflict>()
  const blocked = new Set<string>()
  for (const rule of rules) {
    if (rule.conflictStatus === 'resolved') continue
    for (const targetId of rule.conflictsWith) {
      const other = visible.get(targetId)
      if (!other) continue
      const ruleIds = [rule.id, other.id].sort()
      const status = rule.conflictStatus === 'conflicted' || other.conflictStatus === 'conflicted'
        ? 'conflicted' : 'unresolved'
      const tied = rule.ruleScope === other.ruleScope && rule.ruleSetId === other.ruleSetId &&
        rule.priority === other.priority
      pairs.set(JSON.stringify(ruleIds), { ruleIds, status,
        reason: tied ? '同一规则集中存在同优先级冲突，等待裁决。' : '存在明确的冲突记录，等待裁决。' })
      blocked.add(rule.id)
      blocked.add(other.id)
    }
  }
  const conflicts = [...pairs.values()]
  for (const { id, conflictStatus } of rules) {
    if (blocked.has(id) || (conflictStatus !== 'unresolved' && conflictStatus !== 'conflicted')) continue
    blocked.add(id)
    conflicts.push({ ruleIds: [id], status: conflictStatus, reason: '此规则存在尚未裁决的冲突。' })
  }
  return { blocked, conflicts }
}

function suppress(source: RuleEntry, next: 'overridden' | 'disabled', by: SettingRule) {
  const reason = '已由「' + by.name + '」' + (next === 'overridden' ? '替换。' : '停用。')
  if (source.state === 'active' || source.state === 'directive') {
    source.explanation = reason
    source.state = next
  } else {
    source.explanation += reason
    if (source.state !== next) source.state = 'inactive'
  }
}

export function resolveRules(data: WorldbookData, worldId: string | null, timelineId: string | null) {
  validate(data, worldId, timelineId)
  const rules = data.rules.filter(rule => rule.ruleScope === 'project' ||
    (rule.ruleScope === 'world' ? rule.worldId === worldId : rule.timelineId === timelineId)).sort(order)
  const entries = new Map<string, RuleEntry>()
  const { blocked, conflicts } = conflictsIn(rules)
  let layer: SettingRule['ruleScope'] | undefined
  const inherited = new Set<string>()
  for (const rule of rules) {
    if (layer !== rule.ruleScope) {
      // Sample at the scope boundary so sibling priority cannot decide availability.
      inherited.clear()
      for (const [id, prior] of entries) if (prior.state === 'active') inherited.add(id)
      layer = rule.ruleScope
    }
    const source = rule.supersedesRuleId ? entries.get(rule.supersedesRuleId) : undefined
    const entry: RuleEntry = { rule, state: 'active', chain: [...(source?.chain ?? []), rule],
      explanation: '适用于当前范围，未被下级规则替换。' }
    entries.set(rule.id, entry)
    if (blocked.has(rule.id) || source?.state === 'conflict') {
      entry.state = 'conflict'
      entry.explanation = blocked.has(rule.id) ? '冲突待裁决，暂不生效。' : '来源规则有冲突，暂不生效。'
      continue
    }
    if (!source) continue
    // An extension cannot implicitly reactivate an ancestor disabled in the intervening world.
    if (rule.inheritanceMode === 'extend' && !inherited.has(source.rule.id)) {
      entry.state = 'conflict'
      entry.explanation = '扩展的来源已停用或被替换，请先核对继承关系。'
      conflicts.push({ ruleIds: [source.rule.id, rule.id], status: 'unresolved', reason: entry.explanation })
      continue
    }
    switch (rule.inheritanceMode) {
      case 'override':
        suppress(source, 'overridden', rule)
        entry.explanation = '替换上级规则「' + source.rule.name + '」。'
        break
      case 'disable':
        suppress(source, 'disabled', rule)
        entry.state = 'directive'
        entry.explanation = '在当前范围停用「' + source.rule.name + '」。'
        break
      case 'extend':
        entry.explanation = '扩展「' + source.rule.name + '」，保留原有规则。'
        break
    }
  }
  const rows = [...entries.values()]
  return { effective: rows.filter(row => row.state === 'active').map(row => row.rule), entries: rows, conflicts }
}
