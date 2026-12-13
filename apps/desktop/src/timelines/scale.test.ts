import {expect,it} from 'vitest'
import {FORMAT,positionComparator,readScale,scaleFields,type Scale} from './scale'
import {validate} from './model'
import {diagnose} from './proof'
import {inspectOrder} from './indirectOrder'
import {verifyPositions} from './PositionComparison'
import {conversionText} from './CalendarDefinitionFields'
import type {CalendarDefinition,EventTime,TimelineGraph,TimeRelation} from './types'

const rule:Scale={format:FORMAT,axisId:'397641a0-1221-4500-8899-000000000080',axisName:'海港纪年',
  localAnchor:'10',axisAnchor:'-1',localTicks:'3',axisTicks:'2',description:'潮汐："三回" · \\: "一日"'}
const calendar=(id:string,extra:Partial<Scale>={}):CalendarDefinition=>({id,name:id,worldId:'w',schemaVersion:1,
  status:'active',epoch:'{}',units:'{}',conversion:JSON.stringify({...rule,...extra})})
const a=calendar('a'),b=calendar('b',{localAnchor:'0',axisAnchor:'0',axisTicks:'1'})
const time=(id:string,start:number,calendarId:string):EventTime=>({id,eventId:id,calendarId,start,end:null,timelineId:'t',
  localTimeLabel:id,precision:'exact'})
const first=time('first',11,'a'),second=time('second',-2,'b')
const edge=(source:string,target:string):TimeRelation=>({id:source+target,sourceEventId:source,targetEventId:target,
  timelineId:'t',relationType:'before',description:''})
const graph:TimelineGraph={revision:3,worlds:[{id:'w',name:'港'}],timelines:[{id:'t',worldId:'w',name:'港钟',
  description:'',parentTimelineId:null,branchEventId:null,timeModel:'linear'}],events:[first,second].map(t=>({id:t.id,title:t.id})),
  eventTimes:[first,second],timeRelations:[edge(first.id,second.id)],calendars:[a,b],transfers:[],loops:[]}
const compare=positionComparator(graph)

it('compares negative exact fractions, touching ranges and reversed endpoints without rounding',()=>{
  expect(compare(first,second)).toMatchObject({kind:'comparable',axis:'海港纪年',converted:true,
    left:'-1/3',right:'-2/3',order:'after',gap:'1/3',startDelta:'-1/3'})
  expect(compare({...second,end:-1},first)).toMatchObject({order:'overlap',gap:'0',startDelta:'1/3'})
  expect(compare(second,first)).toMatchObject({order:'before',gap:'1/3'})
  expect(compare(first,{...time('x',12,'a'),end:13})).toMatchObject({converted:false,axis:'a',left:'11',right:'12 至 13',gap:'1'})
})
it('performs every subtraction and product as an integer before reduction',()=>{
  const max=Number.MAX_SAFE_INTEGER
  const c=calendar('a',{localAnchor:String(-max),axisAnchor:String(max),axisTicks:'1000000000',localTicks:'1'})
  const d=calendar('b',{localAnchor:String(-max),axisAnchor:String(max-1),axisTicks:'1000000000',localTicks:'1'})
  expect(positionComparator({...graph,calendars:[c,d]})(time('x',max,'a'),time('y',max,'b'))).toMatchObject({
    left:(BigInt(max)*2000000001n).toString(),order:'after',gap:'1',startDelta:'-1'})
})
it('rejects non-canonical fields and preserves duplicate keys, unknown shapes, large literal integers and future versions',()=>{
  const valid=(conversion:string)=>validate({kind:'putCalendar',calendar:{...a,conversion}},graph)
  expect(scaleFields(JSON.stringify(rule,null,2))).toEqual(rule)
  expect(conversionText(a.conversion,'')).toContain(rule.description)
  for(const bad of [{localTicks:'0'},{localTicks:'1000000001'},{localAnchor:'-0'},{axisName:'\n'},{axisId:'bad'},
    {axisTicks:'01'},{localTicks:'1.0'},{axisAnchor:'9007199254740992'},{axisTicks:2},{next:'field'}]){
    const conversion=JSON.stringify({...rule,...bad})
    expect(valid(conversion)).toBeTruthy()
    expect(readScale({...a,conversion})).toBeNull()
  }
  const dup='{"\\u0061xisTicks":{"a":1},'+a.conversion.slice(1)
  expect(scaleFields(dup)).toBeNull()
  expect(valid(dup)).toBeTruthy()
  const future='{"format":"vss.calendar.scale.v2","n":900719925474099312345}'
  expect(conversionText(future,'')).toBe(future)
  expect(valid(future)).toBeFalsy()
  expect(readScale({...a,schemaVersion:2})).toBeNull()
})
it('requires explicit compatible definitions, applicable worlds, exact placements and a single timeline',()=>{
  for(const t of [{...second,start:null},{...second,end:-3},{...second,coordinateReadOnly:true},
    {...second,timelineId:'other'}, {...second,calendarId:null},{...second,calendarId:'missing'}])
    expect(compare(first,t).kind).toBe('incomparable')
  for(const precision of ['relative','unknown','approximate'] as const)
    expect(compare(first,{...second,precision}).kind).toBe('incomparable')
  for(const other of [calendar('b',{axisId:rule.axisId.slice(0,-1)+'1'}),calendar('b',{axisName:'相同 ID 的不一致名称'}),
    {...b,schemaVersion:2},{...b,worldId:'different'},{...b,conversion:'{}'}])
    expect(positionComparator({...graph,calendars:[a,other]})(first,second).kind).toBe('incomparable')
  expect(positionComparator({...graph,calendars:[a,{...b,status:'archived'}]})(first,second).kind).toBe('comparable')
})
it('checks direct and indirect temporal claims without turning ambiguous placements into positive contradictions',()=>{
  expect(diagnose(graph,'t')[0].message).toContain('海港纪年')
  expect(diagnose({...graph,eventTimes:[first,second,{...first,id:'extra'}]},'t')).toEqual([])
  const chain={...graph,events:[...graph.events,{id:'middle',title:'中间'}],
    eventTimes:[first,second,time('middle',0,'b')],timeRelations:[edge('first','middle'),edge('middle','second')]}
  expect(inspectOrder(chain,'t','first').checks[0]).toMatchObject({status:'conflict',id:'second'})
  expect(inspectOrder({...chain,calendars:[a,{...b,conversion:'{}'}]},'t','first').checks[0].status).toBe('incomparable')
  expect(inspectOrder({...chain,eventTimes:[...chain.eventTimes,{...first,id:'extra'}]},'t','first').checks[0].status).toBe('uncertain')
})
it('rechecks both placements, their sources and calendar definitions before editing',()=>{
  const verify=verifyPositions(graph,first.id,second.id)
  expect(verify(graph)).toBe(true)
  expect(verify({...graph,revision:4})).toBe(false)
  expect(verify({...graph,eventTimes:[first]})).toBe(false)
  expect(verify({...graph,eventTimes:[first,{...second,start:2}]})).toBe(false)
  expect(verify({...graph,events:[{id:first.id,title:'已改名'},graph.events[1]]})).toBe(false)
  expect(verify({...graph,calendars:[a,calendar('b',{localTicks:'5'})]})).toBe(false)
})
