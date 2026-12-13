import {describe,expect,it} from 'vitest'
import {inspectOrder} from '../src/timelines/indirectOrder'
import type {EventTime,TimeRelation,TimelineGraph} from '../src/timelines/types'

const t=(id:string,start:number|null,extra:Partial<EventTime>={}):EventTime=>({id:'t'+id,eventId:id,timelineId:'l',precision:start===null?'unknown':'exact',localTimeLabel:'',start,end:null,...extra})
const r=(id:string,a:string,b:string,kind:TimeRelation['relationType']='before',line:string|null='l'):TimeRelation=>
  ({id,sourceEventId:a,targetEventId:b,relationType:kind,timelineId:line,description:'记录'+id})
const graph:TimelineGraph={revision:0,worlds:[{id:'w',name:'东岸'}],timelines:[{id:'l',worldId:'w',name:'潮口',description:'',
  timeModel:'linear',parentTimelineId:null,branchEventId:null}],events:['a','b','c','d','e'].map(id=>({id,title:'同名'})),
  eventTimes:[t('a',8,{end:10}),t('b',null),t('c',9),t('d',3),t('e',null)],
  timeRelations:[r('ab','a','b'),r('cb','c','b','after')],transfers:[],loops:[]}
describe('indirect time constraints on one world line',()=>{
  it('normalizes after only for traversal and proves incompatible endpoints across an unknown intermediary',()=>{
    const view=inspectOrder(graph,'l','a')
    expect(view.checks.map(c=>[c.id,c.status,c.depth])).toEqual([['c','conflict',2]])
    expect(view.steps('c').map(s=>[s.from,s.to,s.relation.id,s.relation.sourceEventId])).toEqual([['a','b','ab','a'],['b','c','cb','c']])
    expect(inspectOrder({...graph,eventTimes:[t('a',8),t('b',null),t('c',9)]},'l','a').checks[0].status).toBe('compatible')
  })
  it('proves a strict chain against all endpoint overlap claims without assigning coordinates',()=>{
    const g={...graph,eventTimes:[t('a',null),t('b',null),t('c',null)],timeRelations:[...graph.timeRelations,
      r('ac','a','c','overlaps'),r('ca','c','a','simultaneous'),r('extra','a','c','travels_to')]}
    const check=inspectOrder(g,'l','a').checks[0]
    expect(check.status).toBe('conflict');expect(check.annotations.map(v=>v.id)).toEqual(['ac','ca'])
    expect(inspectOrder({...g,eventTimes:[...g.eventTimes,t('b',3,{id:'second'})]},'l','a').checks[0].status).toBe('uncertain')
  })
  it('prefers a determined chain over an ambiguous shorter chain',()=>{
    const g={...graph,eventTimes:[...graph.eventTimes,t('b',3,{id:'return'})],timeRelations:[...graph.timeRelations,
      r('ad','a','d'),r('de','d','e'),r('ec','e','c')]}
    expect(inspectOrder(g,'l','a').steps('c').map(v=>v.relation.id)).toEqual(['ad','de','ec'])
    expect(inspectOrder({...graph,eventTimes:g.eventTimes},'l','a').checks[0].status).toBe('uncertain')
  })
  it('does not compare different calendars, extensions, fuzzy or multiple endpoint coordinates',()=>{
    for(const extra of [{calendarId:'mirror'},{coordinateReadOnly:true},{precision:'relative' as const},{precision:'approximate' as const}]){
      expect(inspectOrder({...graph,eventTimes:[t('a',10,extra),t('b',null),t('c',1)]},'l','a').checks[0].status).toBe('incomparable')
    }
    expect(inspectOrder({...graph,eventTimes:[...graph.eventTimes,t('c',0,{id:'another'})]},'l','a').checks[0].status).toBe('uncertain')
    const clock={id:'clock',name:'两岸历',worldId:'w',schemaVersion:1}
    const explicit={...graph,calendars:[clock],eventTimes:[t('a',10,{calendarId:'clock'}),t('b',null),t('c',1,{calendarId:'clock'})]}
    expect(inspectOrder(explicit,'l','a').checks[0].status).toBe('conflict')
    expect(inspectOrder({...explicit,calendars:[{...clock,schemaVersion:2}]},'l','a').checks[0].status).toBe('incomparable')
  })
  it('excludes other lines, global annotations, transfers, loops, branches and archived identities',()=>{
    for(const ending of [r('bc','b','c','before',null),r('bc','b','c','before','other'),r('bc','b','c','loops_to'),
      r('bc','b','c','travels_to'),r('bc','b','c','branches_to'),r('bc','b','c','merges_into')])
      expect(inspectOrder({...graph,timeRelations:[graph.timeRelations[0],ending]},'l','a').checks).toEqual([])
    expect(inspectOrder({...graph,events:graph.events.map(e=>({...e,archived:e.id==='b'}))},'l','a').checks).toEqual([])
    expect(inspectOrder({...graph,worlds:[]},'l','a').checks).toEqual([])
  })
  it('constructs only the requested proof in long cyclic input',()=>{
    const ids=Array.from({length:6500},(_,i)=>String(i))
    const g={...graph,events:ids.map(id=>({id,title:id})),eventTimes:ids.map(id=>t(id,null)),
      timeRelations:[...ids.slice(1).map((id,i)=>r('r'+id,ids[i],id)),r('close',ids[6499],'0')]}
    const view=inspectOrder(g,'l','0')
    expect(view.checks).toHaveLength(6498);expect(view.steps('6499')).toHaveLength(6499)
  })
})
