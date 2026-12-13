import { invoke } from '@tauri-apps/api/core'

export const valueTypes = {string:'文本',number:'数值',integer:'整数',boolean:'布尔值',object:'对象',array:'列表'} as const
export type JsonValue = string | number | boolean | null | JsonValue[] | {[key:string]:JsonValue}
export interface CharacterState {
  id:string
  characterId:string
  stateCategory:string
  stateName:string
  description:string
  valueType:keyof typeof valueTypes
}
export interface StateChange {
  id:string
  characterId:string
  stateId:string
  eventId:string
  beforeValue:JsonValue
  afterValue:JsonValue
  changeDescription:string
  importance:number
  effectiveEventTimeId:string|null
  transferId:string|null
}
export interface CharacterArc {
  id:string
  characterId:string
  initialState:string
  coreBelief:string
  centralConflict:string
  transformationDirection:string
  finalState:string
  arcType:string
}
export type ArcField = Exclude<keyof CharacterArc,'id'|'characterId'>
export interface ArcReference {
  workId:string;arcId:string;historyId:string;version:number;headVersion:number;fields:ArcField[]
}
export interface ArcVersion {
  reference?:ArcReference
  id:string
  arcId:string
  version:number
  createdAt:number
  action:'created'|'edited'|'removed'
  arc:CharacterArc
}
export interface ArcGraph {
  revision:number
  characters:{id:string;name:string}[]
  events:{id:string;title:string}[]
  worlds:{id:string;name:string}[]
  timelines:{id:string;worldId:string;name:string}[]
  eventTimes:{id:string;eventId:string;timelineId:string;localTimeLabel:string;precision?:string;start?:number|null;end?:number|null;calendarName?:string|null}[]
  transfers:{id:string;triggerEventId:string;sourceTimelineId:string;targetTimelineId:string;sourceEventTimeId:string|null;targetEventTimeId:string|null;transferType:string}[]
  states:CharacterState[]
  changes:(StateChange & {createdAt:number})[]
  arcs:(CharacterArc & {version:number})[]
  arcHistory:ArcVersion[]
}
export type ArcEdit =
  | {kind:'putState';state:CharacterState}
  | {kind:'appendChange';change:StateChange}
  | {kind:'putArc';arc:CharacterArc}
export type ArcAction = Exclude<ArcEdit,{kind:'putArc'}> | {kind:'putArc';arc:CharacterArc;reference?:ArcReference} | {kind:'removeState'|'removeArc';id:string}
export interface ArcWorkspaceProps {
  projectId:string
  documentId:string
  workId:string
  workTitle:string
  initialCharacterId?:string
  initialArcId?:string
  initialChangeId?:string
  initialStateId?:string
  onClose:()=>void
  onDirtyChange?:(dirty:boolean)=>void
}
export interface ArcRequest {
  projectId:string
  documentId:string
  workId:string
  commandId:string
  expectedRevision:number
  action:ArcAction
}
export const readArcGraph = (projectId:string,workId:string) => invoke<ArcGraph>('read_character_arcs',{projectId,workId})
export const mutateArcGraph = (request:ArcRequest) => invoke<ArcGraph>('mutate_character_arcs',{request})
