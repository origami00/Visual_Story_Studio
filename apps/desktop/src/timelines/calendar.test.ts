import {expect,it} from 'vitest'
import {calendarText} from './CalendarDefinitionFields'
import {validate} from './model'
import type {CalendarDefinition,TimelineGraph} from './types'

const graph:TimelineGraph={revision:0,worlds:[{id:'port',name:'港'}],timelines:[],events:[],transfers:[],loops:[],eventTimes:[],timeRelations:[]}
const calendar:CalendarDefinition={id:'cal',name:'潮历',worldId:'port',schemaVersion:1,status:'active',epoch:'{}',units:'{}',conversion:'{}'}
it('shows author prose, absent conversions, and complete structured alternatives without coercing numbers or duplicate keys',()=>{
  expect(calendarText('{}','未提供换算规则')).toBe('未提供换算规则')
  expect(calendarText(' { "description" : "双潮\\n朔日" } ','')).toBe('双潮\n朔日')
  for(const source of ['{"候选":[0,1,7],"刻":900719925474099312345}','{"description":"甲","description":"乙"}','{"description":"说明","扩展":true}','{ "单位":[{"潮":1e999}] }'])
    expect(calendarText(source,'')).toBe(source)
})
it('validates scope, author-supplied object shapes and readable schema versions',()=>{
  expect(validate({kind:'putCalendar',calendar},graph)).toBe('')
  for(const override of [{epoch:'null'},{units:'[1,2]'},{conversion:'{'},{worldId:'another-project'},{schemaVersion:2}])
    expect(validate({kind:'putCalendar',calendar:{...calendar,...override}},graph)).not.toBe('')
})
