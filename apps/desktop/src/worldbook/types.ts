/** Host projections for one active project. IDs, persistence, permissions and revisions belong to the host. */
export interface Scope {
  projectId: string
  snapshot: string
}
export interface RecordKey {
  id: string
  projectId: string
}
export interface Versioned extends RecordKey {
  revision: number
}
export interface WorldFields {
  name: string
  description: string
  worldType: 'main' | 'parallel' | 'alternate' | 'pocket' | 'custom'
  parentWorldId: string | null
}
export interface World extends Versioned, WorldFields { archived?: boolean }
export interface CalendarView extends RecordKey {
  worldId: string | null
  name: string
  epoch: string
  units: string
  conversion: string | null
}
export interface Timeline extends RecordKey {
  name: string
  worldId: string
  archived?: boolean
}

export interface LoreFields {
  name: string
  description: string
  worldId: string | null
  entityType: string
  attributes: readonly { name: string, value: string }[]
  sources: readonly string[]
}
export interface LoreEntity extends Versioned, LoreFields { archived?: boolean }
export interface LoreRelation extends RecordKey {
  sourceEntityId: string
  targetEntityId: string
  relationType: string
  description: string
}
export type TargetType = 'work' | 'storyNode' | 'storyEvent' | 'document' | 'character'
/** The host resolves each target through its dedicated, project-checked reference. */
export interface UsageTarget extends RecordKey {
  type: TargetType
  archived?: boolean
  name: string
  workId: string | null
  worldId: string | null
}
export interface LoreUsage extends RecordKey {
  loreEntityId: string
  targetType: TargetType
  targetId: string
  usageRole: string
  alias: string
  contextNote: string
}

export type RuleValue = string | number | boolean | null
export type RuleValues = Record<string, RuleValue>

export interface SettingRule extends Versioned {
  name: string
  description: string
  ruleScope: 'project' | 'world' | 'timeline'
  worldId: string | null
  timelineId: string | null
  ruleSetId: string
  inheritanceMode: 'inherit' | 'override' | 'extend' | 'disable'
  supersedesRuleId: string | null
  priority: number
  conflictStatus: 'clear' | 'unresolved' | 'conflicted' | 'resolved'
  resolutionNote: string | null
  /** Human-readable presentation of host-validated conditions and consequences. */
  conditions: string
  consequences: string
  conditionValues?: RuleValues
  consequenceValues?: RuleValues
  conflictsWith: readonly string[]
}

export type WorldChange = Scope & {
  kind: 'saveWorld'
  worldId: string | null
  revision: number | null
  fields: WorldFields
}
export type LinkChange = Scope & { entityId: string, revision: number } & (
  | { kind: 'relate', targetEntityId: string, targetRevision: number, relationType: string, description: string }
  | { kind: 'use', targetType: TargetType, targetId: string, usageRole: string, alias: string, contextNote: string }
)

/** Review views are separate from confirmed facts. The labels below are UI states only. */
export interface LoreProposal extends Versioned {
  entityId: string | null
  baseRevision: number | null
  stage: 'proposal' | 'pending'
  fields: LoreFields
}
export interface LoreRevision extends RecordKey {
  entityId: string
  revision: number
  fields: LoreFields
  reason: string
}
export type ProposalChange = Scope & (
  | { kind: 'propose', entityId: string | null, baseRevision: number | null, fields: LoreFields }
  | { kind: 'requestReview' | 'confirm' | 'reject', proposalId: string, revision: number,
      entityId: string | null, baseRevision: number | null }
)
export type RuleFields = Pick<SettingRule,
  'name' | 'description' | 'ruleScope' | 'worldId' | 'timelineId' | 'ruleSetId' |
  'inheritanceMode' | 'supersedesRuleId' | 'priority'> & {
    conditionValues: RuleValues
    consequenceValues: RuleValues
  }
export type RuleChange = Scope & {
  kind: 'saveRule'
  ruleId: string | null
  revision: number | null
  fields: RuleFields
}
export type WorldbookCommand = WorldChange | LinkChange | ProposalChange | RuleChange

export interface WorldbookData extends Scope {
  worlds: readonly World[]
  calendars: readonly CalendarView[]
  timelines: readonly Timeline[]
  entities: readonly LoreEntity[]
  relations: readonly LoreRelation[]
  targets: readonly UsageTarget[]
  usages: readonly LoreUsage[]
  /** Only active rules are provided. */
  rules: readonly SettingRule[]
  proposals: readonly LoreProposal[]
  history: readonly LoreRevision[]
}
