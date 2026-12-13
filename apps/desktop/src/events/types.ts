import { invoke } from '@tauri-apps/api/core'
import type { Work } from '../native'

export interface StoryEvent {
  id: string
  title: string
  description: string
  eventCategory: string
  narrativeFunctions: string[]
  importance: number
}

export const usageRoles = {
  primary: '主要使用', referenced: '引用', adapted: '改编', background: '背景', custom: '自定义',
} as const

export interface EventWorkLink {
  eventId: string
  workId: string
  usageRole: keyof typeof usageRoles
  adaptationNote: string
}

export interface EventRelation {
  id: string
  sourceEventId: string
  targetEventId: string
  relationType: string
  description: string
  isCanonical: boolean
}

export interface EventGraph {
  revision: number
  events: StoryEvent[]
  workLinks: EventWorkLink[]
  relations: EventRelation[]
}

export type EventAction =
  | {kind: 'putEvent'; event: StoryEvent}
  | {kind: 'putWorkLink'; link: EventWorkLink}
  | {kind: 'removeWorkLink'; eventId: string; workId: string}
  | {kind: 'putRelation'; relation: EventRelation}
  | {kind: 'removeRelation'; id: string}

export interface EventRequest {
  projectId: string
  documentId: string
  commandId: string
  expectedRevision: number
  action: EventAction
}

export interface EventWorkspaceProps {
  initialEventId?: string
  initialData?:EventGraph
  initialUsageId?:string
  initialUsageKind?:'eventPresentation'|'incitingIncident'
  onTrace?: (eventId:string)=>void
  projectId: string
  documentId: string
  works: Pick<Work, 'id' | 'title'>[]
  onClose: () => void
  onDirtyChange?: (dirty: boolean) => void
}

export function readEventGraph(projectId: string) {
  return invoke<EventGraph>('read_event_graph', {projectId})
}

export function mutateEventGraph(request: EventRequest) {
  return invoke<EventGraph>('mutate_event_graph', {request})
}

const relationshipNames: Record<string, string> = {
  causes: '导致', enables: '促成', prevents: '阻止', motivates: '驱动', reveals: '揭示',
}
export function relationName(value: string) {
  return Object.hasOwn(relationshipNames, value) ? relationshipNames[value] : value
}
