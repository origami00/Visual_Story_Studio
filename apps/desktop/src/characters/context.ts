import type { JsonValue } from '../arcs/types'
import type { Profile } from './types'

interface Use {id:string; workId:string; work:string; role:string}
export interface EventEvidence {id:string; title:string; description:string; archived:boolean; uses:Use[]}
export interface Position {
  id:string; eventId:string; timelineId:string;timeline:string;model:string;worldId:string;world:string
  calendarId:string|null;calendar:string|null;precision:string;label:string;start:number|null;end:number|null;hasEnd:boolean
}
export interface Change {
  id:string;stateId:string;state:string;category:string;eventId:string;before:JsonValue;after:JsonValue
  description:string;timeId:string|null;transferId:string|null
}
export interface Edge {id:string;fromId:string;from:string;toId:string;to:string;type:string;description:string;startEvent:string|null;endEvent:string|null;status:string}
export interface PersonalContext {
  projectId:string;characterId:string
  cards:{id:string;workId:string;work:string;displayName:string|null;role:string;description:string;active:boolean;profile:Profile}[]
  events:EventEvidence[];times:Position[];changes:Change[];relations:Edge[]
  transfers:{id:string;eventId:string;type:string;description:string;fromWorld:string;fromLine:string;fromLineId:string;fromTimeId:string|null;toWorld:string;toLine:string;toLineId:string;toTimeId:string|null}[]
  appearances:{id:string;nodeId:string;node:string;workId:string;work:string;cardId:string;description:string;archived:boolean}[]
  viewpoints:{id:string;eventId:string;nodeId:string;node:string;workId:string;work:string;description:string;revealOrder:number;archived:boolean}[]
  protagonists:{eventId:string;disruption:string;description:string}[]
  cyclicOrderLines:string[]
  timeRelations:{id:string;from:string;to:string;line:string|null;kind:string}[]
  loops:{id:string;name:string;kind:string;status:string;eventId:string}[]
  arcs:{id:string;workId:string;work:string;type:string;initial:string;final:string;version:number}[]
}
export function describeTime(p:Position){
  const clock=p.label||({exact:'精确时位',approximate:'约略时位',relative:'相对时位',unknown:'时间未知'}[p.precision]??p.precision)
  return [p.world+' / '+p.timeline,clock,p.start===null?'':p.end===null?String(p.start):p.start+'～'+p.end,p.calendar].filter(Boolean).join(' · ')
}

type Order='before'|'after'|'same'|'unknown'
function compare(a:Position|undefined,b:Position|undefined,data:PersonalContext):Order{
  if(!a||!b||a.timelineId!==b.timelineId)return 'unknown'
  if(a.id===b.id)return 'same'
  if(a.model==='paradoxical'||b.model==='paradoxical'||data.cyclicOrderLines.includes(a.timelineId)||
    data.loops.some(l=>(l.eventId===a.eventId||l.eventId===b.eventId)&&(l.kind==='paradox'||l.kind==='unresolved')))return 'unknown'
  const metric=a.calendarId===b.calendarId&&a.precision==='exact'&&b.precision==='exact'&&
    a.start!==null&&b.start!==null&&(!a.hasEnd||a.end!==null&&a.end>=a.start)&&(!b.hasEnd||b.end!==null&&b.end>=b.start)
  let order:Order='unknown'
  if(metric&&a.start!==null&&b.start!==null){
    if((a.end??a.start)<b.start)order='before'
    else if((b.end??b.start)<a.start)order='after'
  }
  // Authored before/after is independent of coordinate conversion. A scoped
  // assertion between unique occurrences supports partial (not causal) order.
  const unique=(event:string)=>data.times.filter(p=>p.timelineId===a.timelineId&&p.eventId===event).length===1
  let authored:Order='unknown'
  let scoped=false
  for(const edge of data.timeRelations){
    if(edge.line!==null&&edge.line!==a.timelineId)continue
    const forward=edge.from===a.eventId&&edge.to===b.eventId
    const reverse=edge.from===b.eventId&&edge.to===a.eventId
    if(!forward&&!reverse)continue
    if(edge.kind==='simultaneous'||edge.kind==='overlaps')return 'unknown'
    if(edge.kind==='before'||edge.kind==='after'){
      const expected=forward?edge.kind:edge.kind==='before'?'after':'before'
      if(order!=='unknown'&&order!==expected||authored!=='unknown'&&authored!==expected)return 'unknown'
      authored=expected
      if(edge.line===a.timelineId)scoped=true
    }
  }
  // Recorded ranges that overlap cannot establish a strict before/after.
  if(metric)return order
  return scoped&&unique(a.eventId)&&unique(b.eventId)?authored:'unknown'
}

export function relationAt(data:PersonalContext,r:Edge,at:Position):string{
  function boundary(event:string|null):Order{
    if(!event)return 'unknown'
    const matches=data.times.filter(p=>p.eventId===event&&p.timelineId===at.timelineId)
    return matches.length===1?compare(matches[0],at,data):'unknown'
  }
  const start=boundary(r.startEvent),end=boundary(r.endEvent)
  if(start==='after'&&(end==='same'||end==='before'))return '未确定 · 边界次序冲突'
  if(r.startEvent&&r.endEvent){
    const a=data.times.filter(p=>p.eventId===r.startEvent&&p.timelineId===at.timelineId)
    const b=data.times.filter(p=>p.eventId===r.endEvent&&p.timelineId===at.timelineId)
    if(a.length===1&&b.length===1&&compare(a[0],b[0],data)==='after')return '未确定 · 边界次序冲突'
  }
  if(end==='before'||end==='same')return '已结束'
  if(start==='after')return '尚未开始'
  if((start==='before'||start==='same')&&(!r.endEvent||end==='after'))return '有效'
  return '未确定'
}

export function stateAt(data:PersonalContext,changes:Change[],at:Position):{change?:Change;reason:string}{
  const times=new Map(data.times.map(t=>[t.id,t]))
  const prior:{c:Change;p:Position}[]=[]
  for(const c of changes){
    const p=c.timeId?times.get(c.timeId):undefined
    if(!p)return {reason:'有变化未定位到生效时位'}
    if(p.timelineId!==at.timelineId)continue
    const order=compare(p,at,data)
    if(order==='unknown')return {reason:'存在不可比较的时位'}
    if(order!=='after')prior.push({c,p})
  }
  // A running candidate is accepted only if a second pass proves every other
  // change strictly precedes it. Equal ticks and competing writes stay unknown.
  let last=prior[0]
  for(const candidate of prior)if(last&&compare(last.p,candidate.p,data)==='before')last=candidate
  if(!last)return {reason:'此线尚无可定位的较早变化'}
  if(prior.some(x=>x!==last&&compare(x.p,last.p,data)!=='before'))return {reason:'多条变化缺少严格先后'}
  return last.c.after===null?{reason:'已记录变化，变化后值未知'}:{change:last.c,reason:''}
}

export type ContextTarget =
  | {kind:'event';id:string;personId:string}
  | {kind:'state';id:string;personId:string}
  | {kind:'node';id:string;personId:string;workId:string}

export function hasSource(data:PersonalContext,target:ContextTarget){
  if(data.characterId!==target.personId)return false
  if(target.kind==='event')return data.events.some(e=>e.id===target.id&&!e.archived)
  if(target.kind==='state')return data.changes.some(c=>c.stateId===target.id)
  return [...data.appearances,...data.viewpoints].some(n=>n.nodeId===target.id&&n.workId===target.workId&&!n.archived)
}
