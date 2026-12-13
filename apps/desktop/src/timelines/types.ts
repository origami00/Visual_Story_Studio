import { invoke } from '@tauri-apps/api/core'

export const models = {
  linear: '线性', branching: '分支', self_consistent_loop: '自洽循环', paradoxical: '悖论', custom: '自定义',
} as const
export const precisions = {exact: '确定', approximate: '模糊', relative: '相对', unknown: '未知'} as const
export const relationTypes = {
  before: '早于', after: '晚于', simultaneous: '同时', overlaps: '重叠',
  loops_to: '循环至', travels_to: '穿越至', branches_to: '分支至', merges_into: '汇合至',
} as const
export const loopTypes = {
  self_consistent: '自洽', bootstrap: '自举', paradox: '悖论', unresolved: '待解释', custom: '自定义',
} as const

export interface Timeline {
  id: string
  worldId: string
  name: string
  description: string
  parentTimelineId: string | null
  branchEventId: string | null
  timeModel: keyof typeof models
}
export interface EventTime {
  id: string
  eventId: string
  timelineId: string
  localTimeLabel: string
  precision: keyof typeof precisions
  start: number | null
  end: number | null
  coordinateReadOnly?: boolean
  calendarId?: string | null
}
export interface TimeRelation {
  id: string
  sourceEventId: string
  targetEventId: string
  timelineId: string | null
  relationType: keyof typeof relationTypes
  description: string
}
export interface TimelineTransfer {
  id: string
  sourceWorldId: string
  sourceTimelineId: string
  targetWorldId: string
  targetTimelineId: string
  triggerEventId: string
  transferType: string
  sourceEventTimeId: string | null
  targetEventTimeId: string | null
  description: string
}
export interface CausalLoop {
  id: string
  name: string
  loopType: keyof typeof loopTypes
  consistencyStatus?:string
  originStatus?:string
  description: string
  events: {eventId: string; role: string}[]
}
export interface CalendarDefinition {
  id:string;name:string;worldId:string|null;schemaVersion:number;status:'draft'|'active'|'archived'
  epoch:string;units:string;conversion:string
}
export type CalendarRecord=Pick<CalendarDefinition,'id'|'name'|'worldId'>&Partial<CalendarDefinition>
export function completeCalendar(c:CalendarRecord):c is CalendarDefinition {
  return typeof c.epoch==='string'&&typeof c.units==='string'&&typeof c.conversion==='string'&&c.schemaVersion!==undefined&&c.status!==undefined
}
export interface TemporalRule {
  id:string;scope:'project'|'world'|'timeline';worldId:string|null;lineId:string|null;name:string
  description:string;status:'draft'|'active'|'unresolved'|'archived';priority:number;schemaVersion:number
  conditions:string;consequences:string
}
export interface TimelineGraph {
  revision: number
  worlds: {id: string; name: string}[]
  events: {id: string; title: string;archived?:boolean}[]
  calendars?: CalendarRecord[]
  timelines: Timeline[]
  eventTimes: EventTime[]
  timeRelations: TimeRelation[]
  transfers: TimelineTransfer[]
  loops: CausalLoop[]
  rules?:TemporalRule[]
}
export type TimelineEdit =
  | {kind: 'putTimeline'; timeline: Timeline}
  | {kind: 'putEventTime'; eventTime: EventTime}
  | {kind: 'putTimeRelation'; relation: TimeRelation}
  | {kind: 'putTransfer'; transfer: TimelineTransfer}
  | {kind: 'putLoop'; loop: CausalLoop}
  | {kind:'putTemporalRule';rule:TemporalRule}
  | {kind:'putCalendar';calendar:CalendarDefinition}

export type TimelineAction = TimelineEdit | {kind: 'removeTimeline' | 'removeEventTime' | 'removeTimeRelation' | 'removeTransfer' | 'removeLoop' | 'removeTemporalRule' | 'archiveCalendar'; id: string}
export interface TimelineRequest {
  projectId: string
  documentId: string
  expectedRevision: number
  commandId: string
  action: TimelineAction
}
export interface TimelineWorkspaceProps {
  initialTimelineId?:string
  initialData?:TimelineGraph
  projectId: string
  documentId: string
  onOpenEvent?: (id:string)=>void
  onOpenNode?: (workId:string,nodeId:string)=>void
  onClose: () => void
  onDirtyChange?: (dirty: boolean) => void
}
export const readTimelineGraph = (projectId: string) =>
  invoke<TimelineGraph>('read_timeline_graph', {projectId})
export const mutateTimelineGraph = (request: TimelineRequest) =>
  invoke<TimelineGraph>('mutate_timeline_graph', {request})
