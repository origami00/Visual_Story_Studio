import {useMemo, useState} from 'react'
import {inspectOrder} from './indirectOrder'
import {calendarName, coordinates} from './model'
import {precisions, relationTypes, type TimelineGraph} from './types'

type Source = 'time'|'relation'|'event'
interface Props {
  graph:TimelineGraph
  lineId:string
  anchor:string
  pending:boolean
  eventsEnabled:boolean
  cancel:()=>void
  follow:(kind:Source,id:string,verify:(current:TimelineGraph)=>boolean)=>void
}
const statuses = {conflict:'已证矛盾',uncertain:'待核实',compatible:'坐标相容',incomparable:'坐标不可比较'}
const pageSize = 20

export function IndirectOrderPanel({graph,lineId,anchor,pending,eventsEnabled,cancel,follow}:Props) {
  const index = useMemo(()=>inspectOrder(graph,lineId,anchor),[graph,lineId,anchor])
  const names = useMemo(()=>new Map(graph.events.map(e=>[e.id,e.title])),[graph])
  const [requested,setRequested] = useState(index.checks[0]?.id ?? ''), [page,setPage] = useState(0)
  const selected = requested ? index.checks.find(c=>c.id===requested) : index.checks[0]
  const path = useMemo(()=>selected ? index.steps(selected.id) : [],[index,selected])
  const startAt = Math.min(page,Math.max(0,Math.ceil(path.length/pageSize)-1))*pageSize
  function openSource(kind:Source,id:string) {
    if (!selected) return
    const proof = (source:TimelineGraph) => {
      const current = inspectOrder(source,lineId,anchor)
      const check = current.checks.find(c=>c.id===selected.id)
      if (!check) return null
      const hops = current.steps(check.id), ids = new Set([anchor,...hops.map(h=>h.to)])
      const places=Array.from(ids,key=>current.positions.get(key)??[])
      const calendars=new Set(places.flat().map(t=>t.calendarId))
      return JSON.stringify([check,hops,places,source.calendars?.filter(c=>calendars.has(c.id)),
        source.events.filter(e=>ids.has(e.id))])
    }
    const shown = proof(graph)
    follow(kind,id,current=>current.revision===graph.revision && shown!==null && proof(current)===shown)
  }
  return <section className="tl-order-audit" aria-label="间接先后核查">
    <h4>间接先后核查</h4>
    {!anchor ? <p>选择上方的跟踪事件，核对从它出发、经过中间事件的先后约束。</p> :
      !selected ? <p>{index.checks.length ? <>原终点已不可通过间接先后链抵达。
          <button type="button" onClick={()=>{cancel();setRequested(index.checks[0].id);setPage(0)}}>查看其他终点</button></> :
          '本线没有从该事件出发的间接先后路径。'}</p> : <>
        <p role="status">共 {index.checks.length} 个间接终点，其中 {index.checks.filter(c=>c.status==='conflict').length} 个存在已证矛盾。</p>
        <label>核查终点<select aria-label="核查终点" value={selected.id} onChange={e=>{cancel();setRequested(e.target.value);setPage(0)}}>
          {index.checks.map(c=><option key={c.id} value={c.id}>{statuses[c.status]} · {names.get(c.id)} · {c.id}</option>)}</select></label>
        <article className={'tl-finding '+selected.status} data-order-end={selected.id} data-order-status={selected.status}>
          <strong>{statuses[selected.status]} · {names.get(anchor)} → {names.get(selected.id)}</strong>
          <ul>{selected.reasons.map(reason=><li key={reason}>{reason}</li>)}</ul>
          <h5>两端时位</h5>
          {[anchor,selected.id].map(id=><div key={id}><b>{names.get(id)}</b>
            {(index.positions.get(id)??[]).map(t=><div key={t.id} data-order-time={t.id}>
              <span>{[coordinates(t),t.localTimeLabel,precisions[t.precision],calendarName(graph,t.calendarId)].filter(Boolean).join(' · ')}</span>
              {!t.coordinateReadOnly && <button type="button" disabled={pending} onClick={()=>openSource('time',t.id)}>核对时位</button>}
              <code>{t.id}</code></div>)}
            {!index.positions.get(id)?.length && <p>本线尚无时位。</p>}</div>)}
          {selected.annotations.length>0 && <><h5>两端的其他标注</h5>{selected.annotations.map(r=>
            <p key={r.id} data-order-alternative={r.id}>{names.get(r.sourceEventId)} {relationTypes[r.relationType]} {names.get(r.targetEventId)}
              <button type="button" disabled={pending} onClick={()=>openSource('relation',r.id)}>打开标注</button></p>)}</>}
          <h5>严格先后链 · {path.length} 步</h5>
          {path.length>pageSize && <nav aria-label="先后链分页"><button type="button" disabled={startAt===0 || pending} onClick={()=>setPage(startAt/pageSize-1)}>上一页</button>
            第 {startAt+1}–{Math.min(path.length,startAt+pageSize)} 步
            <button type="button" disabled={startAt+pageSize>=path.length || pending} onClick={()=>setPage(startAt/pageSize+1)}>下一页</button></nav>}
          <ol start={startAt+1}>{path.slice(startAt,startAt+pageSize).map(s=><li key={s.relation.id} data-order-relation={s.relation.id}>
            <b>{names.get(s.from)} → {names.get(s.to)}</b>
            <p>原标注 · {names.get(s.relation.sourceEventId)} {relationTypes[s.relation.relationType]} {names.get(s.relation.targetEventId)}</p>
            {s.relation.description && <p>{s.relation.description}</p>}
            <button type="button" disabled={pending} onClick={()=>openSource('relation',s.relation.id)}>打开标注</button>
            {eventsEnabled && <button type="button" disabled={pending} onClick={()=>openSource('event',s.to)}>打开事件 {names.get(s.to)}</button>}
            <details><summary>来源标识与时位</summary><code>{s.relation.id}</code>
              {[s.from,s.to].map(id=><p key={id}>{names.get(id)} · {(index.positions.get(id)??[]).length} 个时位 <code>{id}</code>
                {(index.positions.get(id)??[]).map(t=><code key={t.id}>{t.id}</code>)}</p>)}</details>
          </li>)}</ol>
        </article></>}
  </section>
}
