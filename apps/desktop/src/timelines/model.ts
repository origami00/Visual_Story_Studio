import {conversionError} from './scale'
import { completeCalendar, loopTypes, models, precisions, relationTypes, type EventTime, type TimelineAction, type TimelineEdit, type TimelineGraph } from './types'

export function descendants(graph: TimelineGraph, id: string) {
  const result = new Set([id])
  const children = new Map<string, string[]>()
  for (const t of graph.timelines) if (t.parentTimelineId) {
    const entries = children.get(t.parentTimelineId) ?? []
    entries.push(t.id)
    children.set(t.parentTimelineId, entries)
  }
  const queue = [id]
  for (let i = 0; i < queue.length; i++) for (const child of children.get(queue[i]) ?? []) {
    if (!result.has(child)) { result.add(child); queue.push(child) }
  }
  return result
}

export const nouns = {
  putTimeline: '时间线', putEventTime: '事件时间', putTimeRelation: '时间关系', putTransfer: '转移路径', putLoop: '闭环', putTemporalRule:'时空规则', putCalendar:'历法',
} as const

export function current(edit: TimelineEdit, graph: TimelineGraph): TimelineEdit | undefined {
  switch (edit.kind) {
    case 'putTimeline': {
      const timeline = graph.timelines.find(t => t.id === edit.timeline.id)
      return timeline && {kind: edit.kind, timeline}
    }
    case 'putEventTime': {
      const eventTime = graph.eventTimes.find(t => t.id === edit.eventTime.id)
      return eventTime && {kind: edit.kind, eventTime}
    }
    case 'putTimeRelation': {
      const relation = graph.timeRelations.find(r => r.id === edit.relation.id)
      return relation && {kind: edit.kind, relation}
    }
    case 'putTransfer': {
      const transfer = graph.transfers.find(t => t.id === edit.transfer.id)
      return transfer && {kind: edit.kind, transfer}
    }
    case 'putCalendar': {
      const calendar=graph.calendars?.find(c=>c.id===edit.calendar.id)
      return calendar&&completeCalendar(calendar)?{kind:edit.kind,calendar}:undefined
    }
    case 'putTemporalRule': {
      const rule=graph.rules?.find(r=>r.id===edit.rule.id)
      return rule&&{kind:edit.kind,rule}
    }
    case 'putLoop': {
      const loop = graph.loops.find(l => l.id === edit.loop.id)
      return loop && {kind: edit.kind, loop}
    }
  }
}
export function remove(edit: TimelineEdit): TimelineAction {
  switch (edit.kind) {
    case 'putTimeline': return {kind: 'removeTimeline', id: edit.timeline.id}
    case 'putEventTime': return {kind: 'removeEventTime', id: edit.eventTime.id}
    case 'putTimeRelation': return {kind: 'removeTimeRelation', id: edit.relation.id}
    case 'putTransfer': return {kind: 'removeTransfer', id: edit.transfer.id}
    case 'putCalendar': return {kind:'archiveCalendar',id:edit.calendar.id}
    case 'putTemporalRule': return {kind:'removeTemporalRule',id:edit.rule.id}
    case 'putLoop': return {kind: 'removeLoop', id: edit.loop.id}
  }
}

export const eventTitle = (graph: TimelineGraph, id: string) => graph.events.find(e => e.id === id)?.title ?? '未知事件'
export const worldName = (graph: TimelineGraph, id: string) => graph.worlds.find(w => w.id === id)?.name ?? '未知世界'
export const timelineName = (graph: TimelineGraph, id: string) => graph.timelines.find(t => t.id === id)?.name ?? '未知时间线'
export const calendarName = (graph: TimelineGraph, id?: string | null) => id ? graph.calendars?.find(c => c.id === id)?.name ?? '无法读取历法名称' : '本线默认'
export function coordinates(t: EventTime) {
  if (t.start === null) return ''
  return t.end === null ? String(t.start) : t.start + ' 至 ' + t.end
}

export function summary(edit: TimelineEdit, graph: TimelineGraph) {
  switch (edit.kind) {
    case 'putTimeline': {
      const t = edit.timeline
      return [t.name, worldName(graph,t.worldId), models[t.timeModel], t.parentTimelineId && '母线 · ' + timelineName(graph,t.parentTimelineId),
        t.branchEventId && '分支事件 · ' + eventTitle(graph,t.branchEventId), t.description]
    }
    case 'putEventTime': {
      const t = edit.eventTime
      return [eventTitle(graph,t.eventId), timelineName(graph,t.timelineId), calendarName(graph,t.calendarId),
        precisions[t.precision], t.localTimeLabel, coordinates(t)]
    }
    case 'putTimeRelation': {
      const r = edit.relation
      return [eventTitle(graph,r.sourceEventId) + ' ' + relationTypes[r.relationType] + ' ' + eventTitle(graph,r.targetEventId),
        r.timelineId ? timelineName(graph,r.timelineId) : '项目关系',r.description]
    }
    case 'putTransfer': {
      const t = edit.transfer
      const point = (id: string) => {
        const time = graph.eventTimes.find(p => p.id === id)
        return time && (time.localTimeLabel || coordinates(time) || precisions[time.precision])
      }
      return [t.transferType, worldName(graph,t.sourceWorldId) + ' / ' + timelineName(graph,t.sourceTimelineId) + ' → ' +
        worldName(graph,t.targetWorldId) + ' / ' + timelineName(graph,t.targetTimelineId), eventTitle(graph,t.triggerEventId),
        t.sourceEventTimeId && point(t.sourceEventTimeId), t.targetEventTimeId && point(t.targetEventTimeId), t.description]
    }
    case 'putCalendar': {
      const c=edit.calendar
      return [c.name,c.worldId?worldName(graph,c.worldId):'项目通用',c.status,c.epoch,c.units,c.conversion]
    }
    case 'putTemporalRule': {
      const r=edit.rule
      return [r.name,r.scope==='project'?'项目':r.scope==='world'?worldName(graph,r.worldId!):timelineName(graph,r.lineId!),r.status,r.description,r.conditions,r.consequences]
    }
    case 'putLoop': {
      const l = edit.loop
      return [l.name,loopTypes[l.loopType],l.consistencyStatus,l.originStatus,...l.events.map(e => eventTitle(graph,e.eventId) + (e.role ? ' · ' + e.role : '')),l.description]
    }
  }
}

export function axisGroups(times: EventTime[]) {
  const groups = new Map<string | null, EventTime[]>()
  const uncertain: EventTime[] = []
  for (const t of times) {
    if (t.precision !== 'exact' || t.start === null) { uncertain.push(t); continue }
    const key = t.calendarId ?? null
    const group = groups.get(key) ?? []
    group.push(t)
    groups.set(key, group)
  }
  for (const group of groups.values()) group.sort((a,b) => a.start! - b.start!)
  return {groups, uncertain}
}

function summaryDescription(edit: Exclude<TimelineEdit,{kind:'putEventTime'}>) {
  switch (edit.kind) {
    case 'putTimeline': return edit.timeline.description
    case 'putTimeRelation': return edit.relation.description
    case 'putTransfer': return edit.transfer.description
    case 'putCalendar': return ''
    case 'putTemporalRule': return edit.rule.description
    case 'putLoop': return edit.loop.description
  }
}

function isJsonObject(raw:string){
  try{const parsed=JSON.parse(raw);return parsed!==null&&typeof parsed==='object'&&!Array.isArray(parsed)}catch{return false}
}

export function validate(edit: TimelineEdit, graph: TimelineGraph) {
  const size = (text: string) => Array.from(text).length
  if (edit.kind !== 'putEventTime' && size(summaryDescription(edit)) > 20000) return '说明最多 20000 字。'
  switch (edit.kind) {
    case 'putTimeline': {
      const t = edit.timeline
      if (size(t.name) > 150) return '时间线名称最多 150 字。'
      if (!t.name.trim() || !t.worldId) return '请填写时间线名称并选择世界。'
      if (t.parentTimelineId && (graph.timelines.find(p => p.id === t.parentTimelineId)?.worldId !== t.worldId ||
        descendants(graph,t.id).has(t.parentTimelineId))) return '母线须在同一世界，且不能形成父子循环。'
      break
    }
    case 'putEventTime': {
      const t = edit.eventTime
      if (size(t.localTimeLabel) > 2000) return '本地时间描述最多 2000 字。'
      if (!t.eventId || !t.timelineId) return '请选择事件和时间线。'
      if ([t.start,t.end].some(n => n !== null && !Number.isSafeInteger(n))) return '本地坐标须为安全整数。'
      if (t.precision === 'unknown' && (t.start !== null || t.end !== null)) return '未知时间请保留空坐标。'
      if (t.end !== null && t.start === null) return '提供结束坐标前，请先填写开始坐标。'
      if (t.start !== null && t.end !== null && t.end < t.start) return '同历法的结束坐标不能早于开始。'
      break
    }
    case 'putTimeRelation': {
      const r = edit.relation
      if (!r.sourceEventId || !r.targetEventId) return '请选择关系两端的事件。'
      if (r.sourceEventId === r.targetEventId && !['loops_to','travels_to'].includes(r.relationType)) return '同一事件仅可循环或穿越至自身。'
      if (r.timelineId && [r.sourceEventId,r.targetEventId].some(id =>
        !graph.eventTimes.some(t => t.eventId === id && t.timelineId === r.timelineId))) return '该时间线须有两端事件的时间记录。'
      break
    }
    case 'putTransfer': {
      const t = edit.transfer
      if (!t.triggerEventId || !t.transferType.trim() || Array.from(t.transferType).length > 64) return '请选择触发事件，并填写 1 至 64 字的转移类型。'
      if (!t.sourceTimelineId || !t.targetTimelineId) return '请选择来源和目标时间线。'
      break
    }
    case 'putCalendar': {
      const c=edit.calendar
      if(!c.name.trim()||size(c.name)>150)return '请填写 1 至 150 字的历法名称。'
      if(c.schemaVersion!==1)return '这个历法版本仅能查看。'
      if(c.worldId&&!graph.worlds.some(w=>w.id===c.worldId))return '请选择有效的所属世界。'
      if([c.epoch,c.units,c.conversion].some(v=>!isJsonObject(v)))return '纪元、单位和换算规则须为有效的 JSON 对象。'
      const error=conversionError(c.conversion)
      if(error)return error
      break
    }
    case 'putTemporalRule': {
      const r=edit.rule
      if(r.schemaVersion!==1)return '当前规则版本仅能查看。'
      if(!r.name.trim()||size(r.name)>150)return '请填写 1 至 150 字的规则名称。'
      if(!Number.isSafeInteger(r.priority))return '优先级须为安全整数。'
      if(r.scope==='world'&&!graph.worlds.some(w=>w.id===r.worldId)||r.scope==='timeline'&&!graph.timelines.some(t=>t.id===r.lineId))return '请选择有效的规则范围。'
      if([r.conditions,r.consequences].some(v=>!isJsonObject(v)))return '规则条件与结果须为有效的 JSON 对象。'
      break
    }
    case 'putLoop': {
      const l = edit.loop
      if([l.consistencyStatus,l.originStatus].some(v=>v!==undefined&&(!v.trim()||size(v)>150)))return '请填写 1 至 150 字的一致性与起源判断。'
      if (size(l.name) > 150) return '闭环名称最多 150 字。'
      if (!l.name.trim()) return '请填写闭环名称。'
      if (l.events.length > 128) return '每个闭环最多 128 个参与位置。'
      if (l.events.some(m => !m.eventId || size(m.role) > 64)) return '请选择参与事件，每个角色最多 64 字。'
      break
    }
  }
  return ''
}
