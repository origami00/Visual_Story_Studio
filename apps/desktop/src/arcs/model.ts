import { valueTypes, type ArcEdit, type ArcGraph, type CharacterArc, type CharacterState, type JsonValue, type StateChange } from './types'

export interface ValueInput {unknown:boolean; text:string}
export const arcFields: [keyof Omit<CharacterArc,'id'|'characterId'>,string][] = [
  ['arcType','弧光类型'],['initialState','起始状态'],['coreBelief','核心信念'],['centralConflict','核心冲突'],
  ['transformationDirection','转变方向'],['finalState','最终状态'],
]
export const editNames = {putState:'状态定义',appendChange:'变化事实',putArc:'作品弧光'} as const

export const eventName = (g:ArcGraph,id:string) => g.events.find(e=>e.id===id)?.title ?? '无法读取事件'
export function timeName(g:ArcGraph,id:string) {
  const time=g.eventTimes.find(t=>t.id===id)
  if(!time)return '无法读取事件时间'
  const line=g.timelines.find(t=>t.id===time.timelineId)
  const world=g.worlds.find(w=>w.id===line?.worldId)
  const coordinate = time.start == null ? '' : time.end == null ? String(time.start) : time.start+' 至 '+time.end
  const local = [time.localTimeLabel, time.calendarName, coordinate].filter(Boolean).join(' · ') || '未命名时间点'
  const repeated = g.eventTimes.some(other=>other.id!==id && other.eventId===time.eventId &&
    other.timelineId===time.timelineId && other.localTimeLabel===time.localTimeLabel &&
    other.calendarName===time.calendarName && other.start===time.start && other.end===time.end)
  return [world?.name,line?.name,local + (repeated ? ' · '+id.slice(-8) : '')].filter(Boolean).join(' / ')
}
export function transferName(g:ArcGraph,id:string) {
  const t=g.transfers.find(t=>t.id===id)
  if(!t)return '无法读取转移'
  const line=(id:string)=>g.timelines.find(v=>v.id===id)?.name ?? '无法读取时间线'
  return t.transferType + ' · ' + line(t.sourceTimelineId) + ' → ' + line(t.targetTimelineId)
}
export function displayValue(value:JsonValue) {
  if(value===null)return '未知'
  if(typeof value==='string')return value || '空文本'
  if(typeof value==='boolean')return value ? '是' : '否'
  return JSON.stringify(value,null,2)
}
export function defaultInput(kind:CharacterState['valueType'], unknown:boolean):ValueInput {
  return {unknown,text:kind==='boolean'?'true':''}
}
function safeJson(value:unknown, depth=0):boolean {
  if (depth>24) return false
  if (typeof value==='number') return Number.isFinite(value) && (!Number.isInteger(value) || Number.isSafeInteger(value))
  if (value===null || typeof value!=='object') return true
  return Object.values(value).every(item=>safeJson(item,depth+1))
}
export function parseValue(input:ValueInput,type:CharacterState['valueType']):JsonValue {
  if(input.unknown)return null
  const byteLength = (value:unknown) => new TextEncoder().encode(JSON.stringify(value)).length
  if(type==='string'){
    if(byteLength(input.text)>65536)throw Error('单项状态值最多 65536 个 UTF-8 字节。')
    return input.text
  }
  let parsed:unknown
  try { parsed=JSON.parse(input.text) } catch { throw Error('请填写有效的'+valueTypes[type]+'值。') }
  const matches=type==='boolean'?typeof parsed==='boolean':
    type==='integer'?Number.isSafeInteger(parsed):
    type==='number'?typeof parsed==='number':
    type==='array'?Array.isArray(parsed):parsed!==null && typeof parsed==='object' && !Array.isArray(parsed)
  if(!matches || !safeJson(parsed))throw Error('输入须符合'+valueTypes[type]+'类型，数值须在可精确表示的范围内。')
  if(byteLength(parsed)>65536)throw Error('单项状态值最多 65536 个 UTF-8 字节。')
  return parsed as JsonValue
}
export function changeValues(change:StateChange, state:CharacterState, before:ValueInput, after:ValueInput):StateChange {
  const beforeValue=parseValue(before,state.valueType)
  const afterValue=parseValue(after,state.valueType)
  if(beforeValue===null && afterValue===null)throw Error('变化前后至少需要一项已知值。')
  return {...change,beforeValue,afterValue}
}
export function editArc({version: _version,...arc}:CharacterArc & {version:number}):ArcEdit {
  return {kind:'putArc',arc}
}
export function current(edit:ArcEdit,g:ArcGraph):ArcEdit|undefined {
  if(edit.kind==='putState'){
    const state=g.states.find(s=>s.id===edit.state.id)
    return state && {kind:'putState',state}
  }
  if(edit.kind==='putArc'){
    const arc=g.arcs.find(a=>a.id===edit.arc.id)
    return arc && editArc(arc)
  }
  const found=g.changes.find(s=>s.id===edit.change.id)
  if(found){ const {createdAt:_createdAt,...change}=found;return {kind:'appendChange',change} }
}
export function describe(edit:ArcEdit,g:ArcGraph) {
  if(edit.kind==='putArc')return arcFields.map(([key,label])=>label+' · '+(edit.arc[key] || '未填写')).join('\n')
  if(edit.kind==='putState'){
    const s=edit.state
    return [s.stateName,s.stateCategory,valueTypes[s.valueType],s.description].filter(Boolean).join('\n')
  }
  const c=edit.change
  return [eventName(g,c.eventId),displayValue(c.beforeValue)+' → '+displayValue(c.afterValue),c.changeDescription].join('\n')
}
