// P1-04 / D06. A projection from the active project, not a second character store.
export interface Scoped { id: string; projectId: string }
export const profileLabels = {
  identity: '身份', appearance: '外貌', costume: '服装', personality: '性格', habits: '行为习惯',
  motive: '动机', desire: '欲望', goal: '目标', background: '背景经历', ability: '能力', limit: '限制',
} as const
export type Trait = keyof typeof profileLabels
export type Profile = Partial<Record<Trait, string>>
export interface CharacterFields {
  name: string
  characterType: string
  description: string
  aliases: readonly string[]
  profile: Profile
}
export interface Character extends Scoped, CharacterFields {
  revision: number
  archived: boolean
}
export interface Work extends Scoped { title: string; archived: boolean }
export interface WorkFields {
  displayName: string | null
  usageRole: string
  roleDescription: string
  localProfile: Profile
}
export interface WorkLink extends Scoped, WorkFields {
  characterId: string
  workId: string
  active: boolean
}
export interface StoryEvent extends Scoped { title: string; archived: boolean }
export interface RelationFields {
  sourceCharacterId: string
  targetCharacterId: string
  relationType: string
  description: string
  validFromEventId: string | null
}
export interface Relation extends Scoped, RelationFields {
  validToEventId: string | null
  ended: boolean
}

// Read-only evidence resolved by the host from typed links and event records.
// No generic ID pair below is accepted by a write command.
export const referenceLabels = {
  world: '世界', organization: '组织', lore: '设定', timeline: '时间线', event: '事件',
  storyNode: '场景与节点', chapter: '章节', document: '文档', block: '正文', asset: '资产',
} as const
export type ReferenceType = keyof typeof referenceLabels
export interface Reference extends Scoped {
  characterId: string
  type: ReferenceType
  targetId: string
  workId: string | null
  label: string
  context: string
  archived: boolean
}
export interface StateTrace extends Scoped {
  characterId: string
  stateId: string
  stateName: string
  eventId: string
  before: string
  after: string
  description: string
  context: string
}
export interface CharacterData {
  projectId: string
  // Opaque host token for this complete immutable projection.
  snapshot: string
  characters: readonly Character[]
  works: readonly Work[]
  links: readonly WorkLink[]
  relations: readonly Relation[]
  events: readonly StoryEvent[]
  references: readonly Reference[]
  changes: readonly StateTrace[]
}

export type CharacterEdit =
  | { kind: 'saveCharacter'; characterId: string | null; fields: CharacterFields }
  | { kind: 'assignWork'; characterId: string; workId: string; fields: WorkFields }
  | { kind: 'leaveWork'; characterId: string; linkId: string }
  | { kind: 'addRelation'; fields: RelationFields }
  | { kind: 'endRelation'; relationId: string; validToEventId: string }

export interface CharacterCommand {
  projectId: string
  expectedSnapshot: string
  commandId: string
  // Character revisions for all affected endpoints. Link/history records
  // are additionally guarded by expectedSnapshot on the native side.
  revisions: readonly { characterId: string; revision: number }[]
  edit: CharacterEdit
}

export interface CharacterReceipt {
  projectId: string
  commandId: string
  previousSnapshot: string
  snapshot: string
  recordId: string
}
export interface CharacterLocation {
  projectId: string
  snapshot: string
  characterId: string
  referenceId: string
  type: ReferenceType
  targetId: string
  workId: string | null
}
export interface CharacterProps {
  data: CharacterData
  onContextTarget?:(target:import('./context').ContextTarget)=>void
  loadContext?:(projectId:string,characterId:string)=>Promise<import('./context').PersonalContext>
  initialCharacterId?: string
  initialWorkId?: string
  onCommit?: (request: CharacterCommand) => Promise<CharacterReceipt>
  onInspect?: (location: CharacterLocation) => void
  onProtectedChange?: (protectedDraft: boolean) => void
}
