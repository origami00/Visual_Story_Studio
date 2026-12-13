import {useMemo,useState} from 'react'
import {coordinates} from './model'
import {positionComparator} from './scale'
import {precisions,type EventTime,type TimelineGraph} from './types'

function evidence(graph:TimelineGraph,a:string,b:string){
  const times=graph.eventTimes.filter(t=>t.id===a||t.id===b)
  if(times.length!==2)return null
  return JSON.stringify([
    graph.revision,times,
    graph.timelines.filter(l=>l.id===times[0].timelineId),
    graph.events.filter(e=>times.some(t=>t.eventId===e.id)),
    graph.calendars?.filter(c=>times.some(t=>t.calendarId===c.id))
  ])
}
export function verifyPositions(graph:TimelineGraph,a:string,b:string){
  const shown=evidence(graph,a,b)
  return (fresh:TimelineGraph)=>shown!==null&&evidence(fresh,a,b)===shown
}

interface Props{
  graph:TimelineGraph;lineId:string;anchor:string;pending:boolean
  cancel:()=>void;follow:(id:string,verify:(current:TimelineGraph)=>boolean)=>void
}
export function PositionComparison({graph,lineId,anchor,pending,cancel,follow}:Props){
  const choices=useMemo(()=>{
    const names=new Map(graph.events.map(e=>[e.id,e.title]))
    const calendars=new Map((graph.calendars??[]).map(c=>[c.id,c.name]))
    return graph.eventTimes.filter(t=>t.timelineId===lineId).map(t=>{
      const clock=t.calendarId?calendars.get(t.calendarId)??'缺少历法':'本地刻度'
      const label=[names.get(t.eventId)??'已归档事件',clock,coordinates(t),t.localTimeLabel,
        precisions[t.precision],t.id.slice(-6)].filter(Boolean).join(' · ')
      return {t,label}
    })
  },[graph,lineId])
  const primary=anchor?choices.filter(({t})=>t.eventId===anchor):choices
  const [first,setFirst]=useState(''),[second,setSecond]=useState('')
  const a=primary.find(({t})=>t.id===first)?.t
  const b=choices.find(({t})=>t.id===second)?.t
  const result=a&&b&&positionComparator(graph)(a,b)
  if(!primary.length||choices.length<2)return <p>请在同一条时间线上添加至少两个时位。</p>
  const option=({t,label}:typeof choices[number])=><option key={t.id} value={t.id}>{label}</option>
  function open(t:EventTime,label:string){
    if(!a||!b||t.coordinateReadOnly)return null
    return <button type="button" disabled={pending} onClick={()=>follow(t.id,verifyPositions(graph,a.id,b.id))}>{label}</button>
  }
  return <div className="tl-scale-compare">
    <p>按实际坐标对照同一时间线上的两个时位。可在「历法定义」中指定共同刻度。</p>
    <div className="tl-proof-toolbar">
      <label>甲时位<select aria-label="甲时位" value={a?.id??''} onChange={e=>{
        cancel();setFirst(e.target.value);if(e.target.value===second)setSecond('')
      }}><option value="">选择起点</option>{primary.map(option)}</select></label>
      <label>乙时位<select aria-label="乙时位" value={b?.id??''} onChange={e=>{cancel();setSecond(e.target.value)}}>
        <option value="">选择对照</option>{choices.filter(({t})=>t.id!==a?.id).map(option)}</select></label>
    </div>
    {((first&&!a)||(second&&!b))&&<p role="status">所选时位已变化，请重新选择。</p>}
    {a&&b&&result&&<article aria-live="polite" aria-label="时位对照结果">
      {result.kind==='incomparable'?<p><strong>不可比较</strong> · {result.reason}</p>:<>
        <strong>{result.order==='before'?'甲早于乙':result.order==='after'?'甲晚于乙':'同时或区间相交'}</strong>
        <p>{result.converted?'共同刻度':'原始刻度'}「{result.axis}」</p>
        <dl><div><dt>甲</dt><dd>{result.left}</dd></div><div><dt>乙</dt><dd>{result.right}</dd></div>
          <div><dt>起点差（乙 − 甲）</dt><dd>{result.startDelta}</dd></div>
          <div><dt>区间间距</dt><dd>{result.gap}</dd></div>
        </dl></>}
      {open(a,'核对甲时位')}{open(b,'核对乙时位')}
      <details><summary>时位来源</summary><code>甲 · {a.id}</code><code>乙 · {b.id}</code></details>
    </article>}
  </div>
}
