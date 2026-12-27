import { measuredInvoke } from '../historyApi'
import type { Quote } from './paragraphs'

export const categories = {
  bookmark: '书签',
  author_note: '作者笔记',
  narrative_issue: '叙事问题',
  logic_issue: '逻辑问题',
  continuity_issue: '连贯性问题',
  revision_request: '修改建议',
} as const
export type Kind = keyof typeof categories
export type Status = 'open' | 'resolved' | 'dismissed'
export interface Selection extends Quote { chapterId: string }
interface Version { id: string; version: number }
export interface Annotation extends Version {
  kind: Kind
  status: Status
  body: string
  updatedAt: number
  chapterId: string
  quote: string
  start: number | null
  archived: boolean
  readOnly: boolean
}
export interface AnnotationSnapshot {
  rows: Annotation[]
  selectedId: string
  expectedRevision: number
}
export type Action =
  | { op: 'create'; kind: Kind; body: string; target: Selection }
  | (Version & { op: 'edit'; body: string })
  | (Version & { op: 'setStatus'; status: Status })
  | (Version & { op: 'reattach'; target: Selection })
export interface Scope { projectId: string; workId: string; documentId: string; expectedRevision: number }
export interface AnnotationApi {
  list(scope: Scope): Promise<Annotation[]>
  change(scope: Scope, action: Action, commandId: string): Promise<Version>
}

export const annotationApi: AnnotationApi = {
  list: scope => measuredInvoke('list_annotations', { ...scope }),
  change: ({projectId,...scope},action,commandId) =>
    measuredInvoke('change_annotation', {projectId, request: {...scope,action,commandId}}),
}
