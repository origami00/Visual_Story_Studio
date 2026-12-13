import {invoke} from '@tauri-apps/api/core'
import type {EventTime, TimelineGraph, TimeRelation} from './types'

export interface PresentationEvidence {
  id:string;eventId:string;workId:string;nodeId:string;node:string;kind:string;reveal:number
  description:string;viewpoint:string|null;linkId:string
}
export interface TemporalProof {
  projectId:string;documentId:string;workId:string;graph:TimelineGraph;works:{id:string;name:string}[]
  presentations:PresentationEvidence[]
  causalEdges:{id:string;from:string;to:string;kind:string;canonical:boolean;description:string}[]
  rules:{id:string;name:string;scope:string;worldId:string|null;lineId:string|null;description:string;status:string;
    priority:number;conditions:Record<string,unknown>;consequences:Record<string,unknown>}[]
  loopDetails:{id:string;consistency:string;origin:string;rules:Record<string,unknown>}[]
}
export const readProof=(projectId:string,documentId:string)=>invoke<TemporalProof>('read_temporal_proof',{projectId,documentId})

export interface Finding {
  kind:'conflict'|'uncertain';message:string;events:string[];relations:string[];positions:string[]
}
type Edge={id:string;from:string;to:string}

// Retain an actual closed path from the DFS stack. Descendants of a cycle are
// not evidence of membership. Iteration also handles long authored paths.
function cycleWitnesses(edges:Edge[],positions:Map<string,EventTime[]>):Finding[]{
  const next=new Map<string,Edge[]>()
  for(const e of edges){const list=next.get(e.from)??[];list.push(e);next.set(e.from,list)}
  const completed=new Set<string>(),findings:Finding[]=[]
  const reported=new Set<string>()
  for(const root of next.keys()){
    if(completed.has(root))continue
    const path=[{event:root,via:'',index:0}]
    const active=new Map([[root,0]])
    while(path.length){
      const head=path[path.length-1]
      const edge=next.get(head.event)?.[head.index++]
      if(!edge){completed.add(head.event);active.delete(head.event);path.pop();continue}
      if(completed.has(edge.to))continue
      const back=active.get(edge.to)
      if(back===undefined){active.set(edge.to,path.length);path.push({event:edge.to,via:edge.id,index:0});continue}
      // One concrete witness per cycle entry is sufficient to locate this conflict.
      if(reported.has(edge.to))continue
      reported.add(edge.to)
      const segment=path.slice(back)
      const events=segment.map(s=>s.event)
      const unique=events.every(e=>positions.get(e)?.length===1)
      findings.push({kind:unique?'conflict':'uncertain',message:unique?'严格先后形成循环':'先后标注成环，涉及事件的时位不唯一',
        events:[...events,edge.to],relations:[...segment.slice(1).map(s=>s.via),edge.id],positions:[]})
    }
  }
  return findings
}
function exact(t:EventTime){return !t.coordinateReadOnly&&t.precision==='exact'&&t.start!==null&&Number.isSafeInteger(t.start)&&
  (t.end===null||Number.isSafeInteger(t.end)&&t.end>=t.start)}
function coordinatesConflict(r:TimeRelation,a:EventTime,b:EventTime){
  if(!exact(a)||!exact(b)||(a.calendarId??null)!==(b.calendarId??null))return false
  const aStart=a.start!,bStart=b.start!,aEnd=a.end??aStart,bEnd=b.end??bStart
  switch(r.relationType){
    case 'before':return aEnd>=bStart
    case 'after':return bEnd>=aStart
    case 'simultaneous':return aEnd<bStart||bEnd<aStart
    case 'overlaps':return aEnd<bStart||bEnd<aStart
    default:return false
  }
}

export function diagnose(graph:TimelineGraph,lineId:string):Finding[]{
  if(!lineId)return []
  const positions=new Map<string,EventTime[]>()
  for(const t of graph.eventTimes.filter(t=>t.timelineId===lineId)){
    const list=positions.get(t.eventId)??[];list.push(t);positions.set(t.eventId,list)
  }
  const scoped=graph.timeRelations.filter(r=>r.timelineId===lineId)
  const findings:Finding[]=[],edges:Edge[]=[]
  for(const r of scoped){
    if(r.relationType==='before')edges.push({id:r.id,from:r.sourceEventId,to:r.targetEventId})
    if(r.relationType==='after')edges.push({id:r.id,from:r.targetEventId,to:r.sourceEventId})
    const a=positions.get(r.sourceEventId),b=positions.get(r.targetEventId)
    if(a?.length===1&&b?.length===1&&coordinatesConflict(r,a[0],b[0])){
      findings.push({kind:'conflict',message:'时间关系与同历法的确定坐标冲突',events:[r.sourceEventId,r.targetEventId],
        relations:[r.id],positions:[a[0].id,b[0].id]})
    }
  }
  return [...cycleWitnesses(edges,positions),...findings]
}
