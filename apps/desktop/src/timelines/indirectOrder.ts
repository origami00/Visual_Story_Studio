import {hasExactCoordinates} from './proof'
import type {EventTime, TimelineGraph, TimeRelation} from './types'

type Step = {from:string; to:string; relation:TimeRelation}
type Visit = {step:Step; depth:number}
export interface EndCheck {
  id:string
  status:'conflict'|'uncertain'|'compatible'|'incomparable'
  reasons:string[]
  annotations:TimeRelation[]
  depth:number
}

function traverse(start:string, outgoing:Map<string,Step[]>, allowed:(id:string)=>boolean) {
  const visits = new Map<string,Visit>()
  if (!allowed(start)) return visits
  const queue = [start]
  for (let i=0; i<queue.length; i++) {
    const from = queue[i], depth = (visits.get(from)?.depth ?? 0) + 1
    for (const step of outgoing.get(from) ?? []) {
      if (step.to === start || visits.has(step.to) || !allowed(step.to)) continue
      visits.set(step.to,{step,depth})
      queue.push(step.to)
    }
  }
  return visits
}

// Search once per anchor. Keep predecessor records and expand only the chosen
// witness, so a long line with many reachable endpoints stays linear in size.
export function inspectOrder(graph:TimelineGraph, lineId:string, anchor:string) {
  const active = new Set(graph.events.filter(e=>!e.archived).map(e=>e.id))
  const positions = new Map<string,EventTime[]>(), outgoing = new Map<string,Step[]>()
  const parallel = new Map<string,TimeRelation[]>()
  if (active.has(anchor) && graph.timelines.some(line=>line.id===lineId && graph.worlds.some(w=>w.id===line.worldId))) {
    for (const t of graph.eventTimes) {
      if (t.timelineId !== lineId || !active.has(t.eventId)) continue
      const rows = positions.get(t.eventId) ?? []
      rows.push(t); positions.set(t.eventId,rows)
    }
    for (const r of graph.timeRelations) {
      if (r.timelineId !== lineId || !active.has(r.sourceEventId) || !active.has(r.targetEventId)) continue
      if (r.relationType === 'before' || r.relationType === 'after') {
        const from = r.relationType === 'before' ? r.sourceEventId : r.targetEventId
        const to = r.relationType === 'before' ? r.targetEventId : r.sourceEventId
        const rows = outgoing.get(from) ?? []
        rows.push({from,to,relation:r}); outgoing.set(from,rows)
      } else if (r.relationType === 'simultaneous' || r.relationType === 'overlaps') {
        const other = r.sourceEventId === anchor ? r.targetEventId : r.targetEventId === anchor ? r.sourceEventId : null
        if (other) {
          const rows = parallel.get(other) ?? []
          rows.push(r); parallel.set(other,rows)
        }
      }
    }
  }
  const all = traverse(anchor,outgoing,()=>true)
  const unique = traverse(anchor,outgoing,id=>positions.get(id)?.length === 1)
  const supported = new Set(graph.calendars?.filter(c=>c.schemaVersion === 1).map(c=>c.id))
  const checks: EndCheck[] = []
  for (const [id,possible] of all) {
    const known = unique.get(id), route = known ?? possible
    if (route.depth < 2) continue
    const annotations = parallel.get(id) ?? []
    const start = positions.get(anchor), end = positions.get(id)
    const a = start?.length === 1 ? start[0] : undefined, b = end?.length === 1 ? end[0] : undefined
    const comparable = a && b && hasExactCoordinates(a) && hasExactCoordinates(b) &&
      (a.calendarId ?? null) === (b.calendarId ?? null) && (!a.calendarId || supported.has(a.calendarId))
    const reasons: string[] = []
    if (annotations.length) reasons.push('两端另有同时或重叠标注')
    if (comparable && (a.end ?? a.start!) >= b.start!) reasons.push('起始事件结束时，终点事件已经开始')
    const status = !known ? 'uncertain' : reasons.length ? 'conflict' : comparable ? 'compatible' : 'incomparable'
    if (!known) reasons.push('链中有事件缺少唯一时位')
    if (!comparable) reasons.push('两端缺少同一可比较历法的唯一确定坐标')
    if (!reasons.length) reasons.push('端点坐标与严格先后相容')
    checks.push({id,status,reasons,annotations,depth:route.depth})
  }
  const rank = {conflict:0,uncertain:1,incomparable:2,compatible:3}
  checks.sort((a,b)=>rank[a.status]-rank[b.status])
  function steps(end:string) {
    const previous = unique.has(end) ? unique : all
    const path: Step[] = []
    let visit = previous.get(end)
    while (visit) { path.push(visit.step); visit=previous.get(visit.step.from) }
    return path.reverse()
  }
  return {checks,positions,steps}
}
