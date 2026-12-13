import { describe, expect, it } from 'vitest'
import { changeValues, parseValue, timeName } from '../src/arcs/model'
import type { ArcGraph, CharacterState, StateChange } from '../src/arcs/types'

const known = (text:string) => ({unknown:false,text})
const unknown = {unknown:true,text:'retained'}
describe('typed state facts',()=>{
  it('preserves zero, false, empty text and nested JSON, and distinguishes unknown',()=>{
    expect(parseValue(known('0'),'integer')).toBe(0)
    expect(parseValue(known('0.125'),'number')).toBe(.125)
    expect(parseValue(known('false'),'boolean')).toBe(false)
    expect(parseValue(known(''),'string')).toBe('')
    expect(parseValue(known('{"a":[false,null,2]}'),'object')).toEqual({a:[false,null,2]})
    expect(parseValue(known('[0,"x"]'),'array')).toEqual([0,'x'])
    expect(parseValue(unknown,'integer')).toBeNull()
  })
  it('rejects wrong types, unsafe integers, infinities, oversized text and excess nesting',()=>{
    expect(()=>parseValue(known('1.2'),'integer')).toThrow()
    expect(()=>parseValue(known('3e500'),'number')).toThrow()
    expect(()=>parseValue(known('[9007199254740993]'),'array')).toThrow()
    expect(()=>parseValue(known('[]'),'object')).toThrow()
    expect(()=>parseValue(known('甲'.repeat(22000)),'string')).toThrow()
    expect(()=>parseValue(known('['.repeat(26)+'0'+']'.repeat(26)),'array')).toThrow()
  })
  it('requires at least one known value',()=>{
    const state:CharacterState={id:'s',characterId:'p',stateName:'线索',stateCategory:'认知',description:'',valueType:'integer'}
    const change:StateChange={id:'c',stateId:'s',characterId:'p',eventId:'e',beforeValue:null,afterValue:null,changeDescription:'',
      importance:2,effectiveEventTimeId:null,transferId:null}
    expect(()=>changeValues(change,state,unknown,unknown)).toThrow()
    expect(changeValues(change,state,unknown,known('3'))).toMatchObject({beforeValue:null,afterValue:3})
  })
  it('distinguishes times across calendars and ambiguous coincident records',()=>{
    const point={eventId:'e',timelineId:'l',localTimeLabel:'日出',start:2,end:null}
    const graph:ArcGraph={revision:0,characters:[],events:[],states:[],changes:[],arcs:[],arcHistory:[],transfers:[],
      worlds:[{id:'w',name:'港口'}],timelines:[{id:'l',worldId:'w',name:'航线'}],
      eventTimes:[{...point,id:'a',calendarName:'港历'},{...point,id:'b',calendarName:'月历'},{...point,id:'c',calendarName:'月历'}]}
    expect(timeName(graph,'a')).toContain('港历 · 2')
    expect(timeName(graph,'b')).not.toBe(timeName(graph,'c'))
  })
})
