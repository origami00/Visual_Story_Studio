import {describe,expect,it} from 'vitest'
import {diagnose} from './proof'
import type {EventTime,TimelineGraph,TimeRelation} from './types'

const base:TimelineGraph={revision:0,worlds:[],timelines:[],events:[],eventTimes:[],timeRelations:[],transfers:[],loops:[]}
const t=(id:string,tick:number|null,extra:Partial<EventTime>={}):EventTime=>({id:'t'+id,eventId:id,timelineId:'line',precision:'exact',start:tick,end:null,localTimeLabel:'',...extra})
const r=(id:string,a:string,b:string,kind:TimeRelation['relationType']='before',line:string|null='line'):TimeRelation=>({id,sourceEventId:a,targetEventId:b,relationType:kind,timelineId:line,description:''})
describe('recorded temporal evidence',()=>{
  it('produces a closed path by stable ID without attributing adjacent or disconnected events to the cycle',()=>{
    const points=['a','b','c','else'].map(id=>t(id,null,{precision:'relative'}))
    const graph={...base,eventTimes:points,timeRelations:[r('ab','a','b'),r('cb','c','b','after'),r('ca','c','a'),r('ce','c','else')]}
    expect(diagnose(graph,'line')).toEqual([{kind:'conflict',message:'严格先后形成循环',events:['a','b','c','a'],relations:['ab','cb','ca'],positions:[]}])
    expect(diagnose({...graph,eventTimes:[...points,t('a',22,{id:'second visit'})]},'line')[0].kind).toBe('uncertain')
    expect(diagnose(graph,'line','b')[0].events).toEqual(['b','c','a','b'])
    expect(diagnose(graph,'line','else')).toEqual([])
  })
  it('does not combine worlds, global-only claims, loop/travel, simultaneous or branch relations into an artificial order',()=>{
    const graph={...base,eventTimes:[t('a',1),t('b',2)],timeRelations:[r('ab','a','b'),r('ba','b','a','before',null),
      r('other','b','a','before','mirror'),r('loop','b','a','loops_to'),r('return','b','a','travels_to'),r('merge','b','a','merges_into')]}
    expect(diagnose(graph,'line')).toEqual([])
  })
  it('tests numeric evidence only with supported unique exact placements on the same calendar',()=>{
    const graph={...base,timeRelations:[r('ab','a','b')]}
    const once=(a:EventTime,b:EventTime)=>diagnose({...graph,eventTimes:[a,b]},'line')
    expect(once(t('a',5),t('b',2))[0].positions).toEqual(['ta','tb'])
    expect(once(t('a',1,{end:3}),t('b',3))).toHaveLength(1)
    expect(once(t('a',4,{calendarId:'other'}),t('b',1))).toEqual([])
    expect(once(t('a',4,{coordinateReadOnly:true}),t('b',1))).toEqual([])
    expect(once(t('a',4,{precision:'approximate'}),t('b',1))).toEqual([])
    expect(once(t('a',4),t('b',1,{timelineId:'mirror'}))).toEqual([])
    expect(diagnose({...graph,eventTimes:[t('a',3),t('a',4,{id:'another time'}),t('b',2)]},'line')).toEqual([])
  })
  it('can prove opposing authored constraints without assigning dates',()=>{
    const graph={...base,eventTimes:[t('a',null),t('b',null)],timeRelations:[r('ab','a','b'),r('ba','b','a','simultaneous')]}
    expect(diagnose(graph,'line')[0]).toMatchObject({kind:'conflict',relations:['ab','ba'],positions:[]})
  })
  it('does not recurse on an extended partial order',()=>{
    const edges=Array.from({length:8000},(_,i)=>r(String(i),'e'+i,'e'+(i+1)))
    expect(diagnose({...base,timeRelations:edges},'line')).toEqual([])
  })
})
