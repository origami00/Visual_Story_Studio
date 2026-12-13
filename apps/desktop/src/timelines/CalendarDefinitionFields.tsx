import {ScaleFields,scaleSummary} from './ScaleFields'
import {scaleFields,scaleError} from './scale'
import type {CalendarDefinition,CalendarRecord} from './types'

// Complex objects retain their exact source text until the author edits the
// advanced field. The prose form only rewrites a single description it owns.
function simple(raw:string):string|null{
  if(/^\s*\{\s*\}\s*$/.test(raw))return ''
  const description=/^\s*\{\s*"description"\s*:\s*("(?:[^"\\]|\\[\s\S])*")\s*\}\s*$/.exec(raw)
  if(!description)return null
  try{return JSON.parse(description[1]) as string}catch{return null}
}
export function calendarText(raw:string,empty:string){
  const value=simple(raw)
  return value===null?raw:value||empty
}
function Definition({title,value,set,disabled}:{title:string;value:string;set:(v:string)=>void;disabled:boolean}){
  const text=simple(value)
  return <section><label>{title}{text!==null?<textarea aria-label={title} rows={2} disabled={disabled} value={text}
    onChange={e=>set(e.target.value?JSON.stringify({description:e.target.value}):'{}')}/>:<small>含结构化定义，可展开查看{disabled?'':'或修改'}原文。</small>}</label>
    <details><summary>{title}原文</summary><label>{title} JSON 对象<textarea aria-label={title+' JSON 对象'} rows={3} disabled={disabled} value={value}
      onChange={e=>set(e.target.value)}/></label></details></section>
}
export function conversionText(raw:string,empty:string){
  const s=scaleFields(raw)
  return s&&!scaleError(s)?[scaleSummary(s),s.description].filter(Boolean).join('\n'):calendarText(raw,empty)
}
export function CalendarDefinitionFields({calendar,calendars,worlds,used,set}:{calendar:CalendarDefinition;calendars:CalendarRecord[];worlds:{id:string;name:string}[];
  used:boolean;set:(c:CalendarDefinition)=>void}){
  const update=(fields:Partial<CalendarDefinition>)=>set({...calendar,...fields})
  return <>
    <label>历法名称<input aria-label="历法名称" value={calendar.name} onChange={e=>update({name:e.target.value})}/></label>
    <div className="ev-field-pair"><label>历法适用世界<select aria-label="历法适用世界" value={calendar.worldId??''} onChange={e=>update({worldId:e.target.value||null})}>
      <option value="">项目通用</option>{worlds.map(w=><option value={w.id} key={w.id}>{w.name}</option>)}</select></label>
      <label>历法状态<select aria-label="历法状态" value={calendar.status} onChange={e=>update({status:e.target.value as CalendarDefinition['status']})}>
        <option value="active">生效</option><option value="draft">草稿</option><option value="archived">归档</option></select></label></div>
    {used&&<p>已有事件时位采用此历法。若需更换计时定义，可复制为新历法。</p>}
    <Definition title="纪元说明" value={calendar.epoch} set={epoch=>update({epoch})} disabled={used}/>
    <Definition title="单位说明" value={calendar.units} set={units=>update({units})} disabled={used}/>
    <ScaleFields calendar={calendar} calendars={calendars} description={simple(calendar.conversion)} set={conversion=>update({conversion})} disabled={used}/>
    <Definition title="换算规则" value={calendar.conversion} set={conversion=>update({conversion})} disabled={used}/>
  </>
}
