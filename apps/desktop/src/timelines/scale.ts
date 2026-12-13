import {completeCalendar,type CalendarRecord,type EventTime,type TimelineGraph} from './types'

export const FORMAT='vss.calendar.scale.v1'
const keys=['format','axisId','axisName','localAnchor','axisAnchor','localTicks','axisTicks','description'] as const
export type Scale=Record<typeof keys[number],string>

// An object of flat strings is the only shape this editor owns. Reject
// duplicate keys (also escaped ones) before JSON.parse can collapse them.
// Opaque, future or ambiguous conversions stay in the source editor.
export function scaleFields(raw:string):Scale|null{
  if(!raw.startsWith('{')&&!raw.trimStart().startsWith('{'))return null
  try{
    const obj:unknown=JSON.parse(raw)
    if(!obj||typeof obj!=='object'||Array.isArray(obj)||Object.keys(obj).length!==keys.length)return null
    const scale=obj as Scale
    if(scale.format!==FORMAT||!keys.every(k=>Object.hasOwn(obj,k)&&typeof scale[k]==='string'))return null
    // All final values are strings. A repeated key necessarily introduced an
    // additional colon outside a quoted string, even if its value was nested.
    let count=0,quoted=false
    for(let i=0;i<raw.length;i++){
      if(quoted&&raw[i]==='\\')i++
      else if(raw[i]==='"')quoted=!quoted
      else if(!quoted&&raw[i]===':')count++
    }
    return count===keys.length?scale:null
  }catch{return null}
}
const integer=(v:string)=>/^(?:0|-?[1-9]\d*)$/.test(v)&&Number.isSafeInteger(Number(v))
const ticks=(v:string)=>integer(v)&&Number(v)>0&&Number(v)<=1_000_000_000
export function scaleError(scale:Scale){
  if(!/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(scale.axisId))return '共同刻度标识无效，请重新选择。'
  if(!scale.axisName.trim()||Array.from(scale.axisName).length>100||/[\u0000-\u001f\u007f-\u009f]/.test(scale.axisName))
    return '请填写 1 至 100 字的共同刻度名称，不含控制字符。'
  if(scale.description.includes('\0'))return '换算规则不能含空字符。'
  if(!integer(scale.localAnchor)||!integer(scale.axisAnchor))return '两个基准值都须为安全整数，不带前导零。'
  if(!ticks(scale.localTicks)||!ticks(scale.axisTicks))return '步长须为 1 至 1000000000 之间的整数，不带前导零。'
  return ''
}
export function conversionError(raw:string){
  // The native validator also rejects hidden duplicate tags.
  try{
    if(JSON.parse(raw)?.format!==FORMAT)return ''
    const scale=scaleFields(raw)
    return scale?scaleError(scale):'共同刻度缺少字段，或有重复、未知及非文本字段。'
  }catch{return '换算规则须为有效的 JSON 对象。'}
}
export function readScale(c:CalendarRecord|undefined):Scale|null{
  if(!c||!completeCalendar(c)||c.schemaVersion!==1)return null
  const s=scaleFields(c.conversion)
  return s&&!scaleError(s)?s:null
}
export function hasExactCoordinates(t:EventTime){return !t.coordinateReadOnly&&t.precision==='exact'&&t.start!==null&&Number.isSafeInteger(t.start)&&
  (t.end===null||Number.isSafeInteger(t.end)&&t.end>=t.start)}

type Fraction={n:bigint;d:bigint}
function fraction(n:bigint,d:bigint):Fraction{
  let a=n<0n?-n:n,b=d
  while(b!==0n){const r=a%b;a=b;b=r}
  return {n:n/a,d:d/a}
}
function toAxis(t:number,s?:Scale){
  if(!s)return {n:BigInt(t),d:1n}
  const d=BigInt(s.localTicks)
  return fraction((BigInt(t)-BigInt(s.localAnchor))*BigInt(s.axisTicks)+BigInt(s.axisAnchor)*d,d)
}
const delta=(x:Fraction,y:Fraction)=>fraction(x.n*y.d-y.n*x.d,x.d*y.d)
export const exactLabel=(v:Fraction)=>v.d===1n?v.n.toString():v.n+'/'+v.d
function span(t:EventTime,s?:Scale){
  const start=toAxis(t.start!,s),end=t.end===null?start:toAxis(t.end,s)
  return {start,end,text:exactLabel(start)+(t.end===null?'':' 至 '+exactLabel(end))}
}
function result(a:EventTime,b:EventTime,axis:string,first?:Scale,second?:Scale){
  const left=span(a,first),right=span(b,second)
  const before=delta(right.start,left.end),after=delta(left.start,right.end)
  const order=before.n>0n?'before':after.n>0n?'after':'overlap'
  return {kind:'comparable' as const,axis,converted:!!first,left:left.text,right:right.text,
    order,gap:exactLabel(order==='before'?before:order==='after'?after:{n:0n,d:1n}),
    startDelta:exactLabel(delta(right.start,left.start))}
}
const incomparable=(reason:string)=>({kind:'incomparable' as const,reason})

// Build the lookup once per snapshot. No wall time, narrative index, or
// causal edge participates in this calculation.
export function positionComparator(graph:TimelineGraph){
  const worlds=new Map(graph.timelines.map(line=>[line.id,line.worldId]))
  const calendars=new Map((graph.calendars??[]).map(c=>[c.id,c]))
  const scales=new Map<string,Scale|null>()
  function scale(c:CalendarRecord){
    if(!scales.has(c.id))scales.set(c.id,readScale(c))
    return scales.get(c.id)
  }
  return (a:EventTime,b:EventTime)=>{
    if(a.timelineId!==b.timelineId)return incomparable('来自不同时间线。')
    if(!hasExactCoordinates(a)||!hasExactCoordinates(b))return incomparable('需要两个具有确定坐标的时位。')
    if(a.calendarId==null&&b.calendarId==null)return result(a,b,'时间线本地刻度')
    const world=worlds.get(a.timelineId)
    if(!world)return incomparable('时间线已不存在。')
    const first=a.calendarId?calendars.get(a.calendarId):undefined
    const second=b.calendarId?calendars.get(b.calendarId):undefined
    for(const [id,c] of [[a.calendarId,first],[b.calendarId,second]] as const){
      if(id!=null&&(!c||c.schemaVersion!==1||(c.worldId!==null&&c.worldId!==world)))
        return incomparable('历法缺失、版本不支持或不适用于此世界。')
    }
    if((a.calendarId??null)===(b.calendarId??null))return result(a,b,first?.name??'时间线本地刻度')
    if(!first||!second)return incomparable('未指定历法的本地坐标无法跨历法换算。')
    const x=scale(first),y=scale(second)
    if(!x||!y)return incomparable('两个历法都须明确设置共同刻度。')
    if(x.axisId!==y.axisId||x.axisName!==y.axisName)return incomparable('两个历法的共同刻度不一致。同名不代表同一刻度。')
    return result(a,b,x.axisName,x,y)
  }
}
