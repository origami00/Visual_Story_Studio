/** Projection of active D02 nodes from one work and template. The host owns all identities. */
export interface SceneScope {
  projectId: string
  workId: string
  templateId: string
  /** Opaque concurrency token covering nodes, relationships and available links. */
  snapshot: string
}

export interface SceneFields {
  title: string
  summary: string
  status: string
  goal: string
  conflict: string
  outcome: string
  time: string
  place: string
  progress: number
  characterIds: readonly string[]
  eventIds: readonly string[]
  documentIds: readonly string[]
}

export interface SceneNode extends SceneFields {
  id: string
  workId: string
  templateId: string
  levelId: string
  parentId: string | null
  sortOrder: number
  revision: number
  /** Resolved by the host from the level identity, never the display name. */
  isScene: boolean
}

/** Each choice has already been resolved through its work link by the host. */
export interface SceneReference {
  id: string
  name: string
  projectId: string
  workId: string
}
export type ReferenceKind = 'character' | 'event' | 'document'

/** A note on the source node. A resolved note also projects an existing node relation. */
export interface SceneClue {
  id: string
  workId: string
  sourceId: string
  text: string
  targetId: string | null
}

export interface ChapterLink {
  id: string
  nodeId: string
  documentId: string
  chapterId: string
  chapterTitle: string
  chapterArchived: boolean
}

export interface SceneBoardData extends SceneScope {
  readOnlyReferences?:readonly ReferenceKind[]
  archivedScenes?:readonly {id:string;title:string;revision:number}[]
  /** StructureView does not carry scene metadata. Never expose placeholders as author data. */
  structureOnly?: true
  chapterLinks?: readonly ChapterLink[]
  nodes: readonly SceneNode[]
  characters: readonly SceneReference[]
  events: readonly SceneReference[]
  documents: readonly SceneReference[]
  clues: readonly SceneClue[]
  statuses: readonly { id: string, name: string }[]
}

export interface SceneMove extends SceneScope {
  kind: 'move'
  nodeId: string
  parentId: string | null
  expected: readonly { id: string, sortOrder: number, revision: number }[]
  orderedIds: readonly string[]
}

export interface SceneEdit extends SceneScope {
  kind: 'edit'
  nodeId: string
  revision: number
  fields: SceneFields
}

export type ClueChange = SceneScope & {
  nodeId: string
  revision: number
} & (
  | { kind: 'addClue', text: string }
  | { kind: 'resolveClue', clueId: string, targetId: string, targetRevision: number }
  | { kind: 'reopenClue', clueId: string, targetId: string, targetRevision: number }
)

export type SceneCommand = SceneMove | SceneEdit | ClueChange
export type SceneView = 'cards' | 'list' | 'clues'
export type SceneJump = (kind: ReferenceKind, id: string) => void
