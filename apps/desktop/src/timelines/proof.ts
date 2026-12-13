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
  loopDetails:{id:string;rules:string}[]
}
export const readProof=(projectId:string,documentId:string)=>invoke<TemporalProof>('read_temporal_proof',{projectId,documentId})

export interface Finding {
  kind:'conflict'|'uncertain';message:string;events:string[];relations:string[];positions:string[]
}
type Edge={id:string;from:string;to:string}

// Kosaraju's two iterative passes keep long paths safe and identify each
// mutually reachable component once. A return path provides concrete evidence,
// while downstream events are never labelled as members of the cycle.
function cycleWitnesses(edges:Edge[],positions:Map<string,EventTime[]>,focus?:string):Finding[]{
  const forward=new Map<string,Edge[]>(),reverse=new Map<string,string[]>()
  for(const edge of edges){
    const out=forward.get(edge.from)??[];out.push(edge);forward.set(edge.from,out)
    const incoming=reverse.get(edge.to)??[];incoming.push(edge.from);reverse.set(edge.to,incoming)
  }
  const finished:string[]=[],seen=new Set<string>()
  for(const root of forward.keys()){
    if(seen.has(root))continue
    const stack=[{id:root,next:0}];seen.add(root)
    while(stack.length){
      const frame=stack[stack.length-1],edge=forward.get(frame.id)?.[frame.next++]
      if(!edge){finished.push(frame.id);stack.pop()}
      else if(!seen.has(edge.to)){seen.add(edge.to);stack.push({id:edge.to,next:0})}
    }
  }
  const findings:Finding[]=[]
  seen.clear()
  for(let i=finished.length-1;i>=0;i--){
    const root=finished[i]
    if(seen.has(root))continue
    const component=new Set([root]),stack=[root];seen.add(root)
    while(stack.length){
      const id=stack.pop()!
      for(const adjacent of reverse.get(id)??[]){
        if(!seen.has(adjacent)){seen.add(adjacent);component.add(adjacent);stack.push(adjacent)}
      }
    }
    if(component.size<2||focus&&!component.has(focus))continue
    const start=focus??root,via=new Map<string,Edge>(),queue=[start]
    let closing:Edge|undefined
    for(let j=0;j<queue.length&&!closing;j++)for(const edge of forward.get(queue[j])??[]){
      if(!component.has(edge.to))continue
      if(edge.to===start){closing=edge;break}
      if(!via.has(edge.to)){via.set(edge.to,edge);queue.push(edge.to)}
    }
    if(!closing)continue
    let previous=closing.from
    const path=[closing]
    while(previous!==start){const edge=via.get(previous)!;path.push(edge);previous=edge.from}
    path.reverse()
    const events=[start,...path.map(e=>e.to)]
    const unique=events.every(e=>positions.get(e)?.length===1)
    findings.push({kind:unique?'conflict':'uncertain',message:unique?'严格先后形成循环':'先后标注成环，涉及事件的时位不唯一',
      events,relations:path.map(e=>e.id),positions:[]})
  }
  return findings
}
export function hasExactCoordinates(t:EventTime){return !t.coordinateReadOnly&&t.precision==='exact'&&t.start!==null&&Number.isSafeInteger(t.start)&&
  (t.end===null||Number.isSafeInteger(t.end)&&t.end>=t.start)}
function coordinatesConflict(r:TimeRelation,a:EventTime,b:EventTime){
  if(!hasExactCoordinates(a)||!hasExactCoordinates(b)||(a.calendarId??null)!==(b.calendarId??null))return false
  const aStart=a.start!,bStart=b.start!,aEnd=a.end??aStart,bEnd=b.end??bStart
  switch(r.relationType){
    case 'before':return aEnd>=bStart
    case 'after':return bEnd>=aStart
    case 'simultaneous':return aEnd<bStart||bEnd<aStart
    case 'overlaps':return aEnd<bStart||bEnd<aStart
    default:return false
  }
}

export function diagnose(graph:TimelineGraph,lineId:string,focus?:string):Finding[]{
  if(!lineId)return []
  const positions=new Map<string,EventTime[]>()
  for(const t of graph.eventTimes.filter(t=>t.timelineId===lineId)){
    const list=positions.get(t.eventId)??[];list.push(t);positions.set(t.eventId,list)
  }
  const scoped=graph.timeRelations.filter(r=>r.timelineId===lineId)
  const findings:Finding[]=[],edges:Edge[]=[]
  const pair=(a:string,b:string)=>JSON.stringify(a<b?[a,b]:[b,a])
  const parallel=new Map<string,TimeRelation>()
  for(const r of scoped)if(r.relationType==='simultaneous'||r.relationType==='overlaps')parallel.set(pair(r.sourceEventId,r.targetEventId),r)
  for(const r of scoped){
    if(r.relationType==='before')edges.push({id:r.id,from:r.sourceEventId,to:r.targetEventId})
    if(r.relationType==='after')edges.push({id:r.id,from:r.targetEventId,to:r.sourceEventId})
    const a=positions.get(r.sourceEventId),b=positions.get(r.targetEventId)
    const other=parallel.get(pair(r.sourceEventId,r.targetEventId))
    if(other&&(r.relationType==='before'||r.relationType==='after')){
      const unique=a?.length===1&&b?.length===1
      findings.push({kind:unique?'conflict':'uncertain',message:unique?'严格先后与同时或重叠标注冲突':'先后与同时标注涉及多个可能时位',
        events:[r.sourceEventId,r.targetEventId],relations:[r.id,other.id],positions:[]})
    }
    if(a?.length===1&&b?.length===1&&coordinatesConflict(r,a[0],b[0])){
      findings.push({kind:'conflict',message:'时间关系与同历法的确定坐标冲突',events:[r.sourceEventId,r.targetEventId],
        relations:[r.id],positions:[a[0].id,b[0].id]})
    }
  }
  const uniqueEdges=edges.filter(e=>positions.get(e.from)?.length===1&&positions.get(e.to)?.length===1)
  const known=cycleWitnesses(uniqueEdges,positions,focus)
  const uncertain=uniqueEdges.length===edges.length?[]:cycleWitnesses(edges,positions,focus).filter(f=>f.kind==='uncertain')
  return [...known,...uncertain,...findings.filter(f=>!focus||f.events.includes(focus))]
}
