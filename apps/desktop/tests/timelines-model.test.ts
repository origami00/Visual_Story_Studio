import { expect, it } from 'vitest'
import { axisGroups, descendants, validate } from '../src/timelines/model'
import type { EventTime, TimelineGraph } from '../src/timelines/types'

const graph:TimelineGraph = {revision:0,worlds:[],events:[],calendars:[],timelines:[],eventTimes:[],timeRelations:[],transfers:[],loops:[]}
const point:EventTime={id:'p',eventId:'a',timelineId:'line',localTimeLabel:'',precision:'exact',start:1,end:2}
it('orders comparable times only within the same calendar and leaves narrative sequence intact',()=>{
  const later={...point,id:'q',start:5,end:8}
  const other={...point,id:'r',calendarId:'elsewhere'}
  const vague={...point,id:'s',precision:'approximate' as const}
  const input=[later,other,vague,point]
  const {groups,uncertain}=axisGroups(input)
  expect(groups.get(null)).toEqual([point,later])
  expect(groups.get('elsewhere')).toEqual([other])
  expect(uncertain).toEqual([vague])
  expect(input).toEqual([later,other,vague,point])
})
it('does not assign an unknown event a coordinate or accept an inverted local interval',()=>{
  for(const values of [{precision:'unknown' as const},{start:null},{start:9},{start:2**53}]){
    expect(validate({kind:'putEventTime',eventTime:{...point,...values}},graph)).not.toBe('')
  }
  expect(validate({kind:'putEventTime',eventTime:{...point,precision:'unknown',start:null,end:null}},graph)).toBe('')
})
it('recognizes descendants safely even in an inconsistent snapshot',()=>{
  const template={worldId:'w',name:'line',description:'',branchEventId:null,timeModel:'linear' as const}
  const timelines=[{...template,id:'a',parentTimelineId:'b'}, {...template,id:'b',parentTimelineId:'a'}, {...template,id:'c',parentTimelineId:'b'}]
  expect(descendants({...graph,timelines},'a')).toEqual(new Set(['a','b','c']))
})
