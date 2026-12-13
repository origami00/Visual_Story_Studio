import {useEffect,useMemo,useRef,useState} from 'react'
import {calendarName,coordinates} from './model'
import {diagnose,readProof,type TemporalProof} from './proof'
import {IndirectOrderPanel} from './IndirectOrderPanel'
import {PositionComparison} from './PositionComparison'
import {calendarText,conversionText} from './CalendarDefinitionFields'
import {completeCalendar,loopTypes,precisions,relationTypes,type TimelineEdit,type TimelineGraph} from './types'

interface Props {
  projectId:string;documentId:string;lineId:string;worldId:string;revision:number;refresh:number
  onOpenEvent?:(id:string)=>void;onOpenNode?:(workId:string,nodeId:string)=>void
  onEdit:(edit:TimelineEdit,snapshot?:TimelineGraph)=>void
}
type Target=({kind:'event'|'relation'|'loop'|'time'|'rule'|'calendar'|'copyCalendar';id:string}|{kind:'node';id:string;workId:string;eventId:string;nodeId:string}) & {verify?:(graph:TimelineGraph)=>boolean}
const panels={actual:'实际时序',compare:'时位对照',narrative:'作品呈现',causal:'事件因果',loops:'穿越与闭环',checks:'矛盾核查',rules:'时空规则',calendars:'历法定义'} as const
type Panel=keyof typeof panels
const knownStatus:Record<string,string>={active:'生效',draft:'草稿',archived:'归档',unresolved:'待确定',consistent:'自洽',inconsistent:'不一致',known:'已知',unknown:'未知'}
function label(s:string){return knownStatus[s]??s}

export function TemporalProofView(props:Props){
  const {projectId,documentId,lineId,revision,refresh}=props
  const [data,setData]=useState<TemporalProof>(),[error,setError]=useState(''),[attempt,retry]=useState(0)
  const [reloading,setReloading]=useState(true)
  const [pending,setPending]=useState(false),epoch=useRef(0),navigation=useRef(0)
  function cancelNavigation(){navigation.current++;setPending(false)}
  useEffect(()=>{cancelNavigation();return ()=>{navigation.current++}},[lineId,projectId,documentId,revision,refresh,attempt])
  useEffect(()=>{
    const ticket=++epoch.current
    setReloading(true);setError('');setPending(false)
    readProof(projectId,documentId).then(value=>{
      if(value.projectId!==projectId||value.documentId!==documentId)throw Error('时间证据不属于当前项目与文档。')
      if(ticket===epoch.current){setData(value);setReloading(false)}
    }).catch(e=>{if(ticket===epoch.current){setData(undefined);setError(String(e));setReloading(false)}})
    return ()=>{epoch.current++}
  },[projectId,documentId,revision,refresh,attempt])
  async function follow(target:Target){
    const ticket=++navigation.current
    setError('');setPending(true)
    try{
      const fresh=await readProof(projectId,documentId)
      if(ticket!==navigation.current)return
      if(fresh.projectId!==projectId||fresh.documentId!==documentId)throw Error('来源所属项目发生变化。')
      if(target.verify && !target.verify(fresh.graph)){
        setData(fresh)
        throw Error('先后链或来源记录已变化，请核对重新读取的证据。')
      }
      if(target.kind==='event'&&fresh.graph.events.some(e=>e.id===target.id&&!e.archived))props.onOpenEvent?.(target.id)
      else if(target.kind==='node'&&fresh.presentations.some(p=>p.id===target.id&&p.nodeId===target.nodeId&&p.workId===target.workId&&p.eventId===target.eventId))
        props.onOpenNode?.(target.workId,target.nodeId)
      else if(target.kind==='calendar'||target.kind==='copyCalendar'){
        const c=fresh.graph.calendars?.find(r=>r.id===target.id&&r.schemaVersion===1)
        if(!c||!completeCalendar(c))throw Error('历法版本已变化或不可编辑。')
        props.onEdit({kind:'putCalendar',calendar:target.kind==='calendar'?c:{...c,id:crypto.randomUUID(),name:'',status:'draft'}})
        return
      }
      else if(target.kind==='rule'){const row=fresh.graph.rules?.find(r=>r.id===target.id&&r.schemaVersion===1);if(row){props.onEdit({kind:'putTemporalRule',rule:row});return}throw Error('规则版本已变化或不可编辑。')}
      else if(target.kind==='relation'){const row=fresh.graph.timeRelations.find(r=>r.id===target.id);if(row){props.onEdit({kind:'putTimeRelation',relation:row},target.verify?fresh.graph:undefined);return}throw Error('时间关系已变化。')}
      else if(target.kind==='loop'){const row=fresh.graph.loops.find(r=>r.id===target.id);if(row){props.onEdit({kind:'putLoop',loop:row});return}throw Error('闭环已变化。')}
      else if(target.kind==='time'){const row=fresh.graph.eventTimes.find(r=>r.id===target.id&&!r.coordinateReadOnly);if(row){props.onEdit({kind:'putEventTime',eventTime:row},target.verify?fresh.graph:undefined);return}throw Error('时位不可编辑。')}
      else throw Error('这条来源记录已变更，请重读证据。')
    }catch(e){if(navigation.current===ticket)setError(String(e))}
    finally{if(navigation.current===ticket)setPending(false)}
  }
  return <div className="tl-proof" aria-label="时序证据">
    {error&&<p role="alert">{error} <button type="button" onClick={()=>retry(x=>x+1)}>重读证据</button></p>}
    {!data&&!error&&<p role="status">正在读取同一项目快照…</p>}
    {data&&data.projectId===projectId&&data.documentId===documentId&&<div inert={reloading} aria-busy={reloading}><Evidence data={data} lineId={lineId} worldId={props.worldId} follow={follow} pending={pending}
      cancelNavigation={cancelNavigation} onEdit={props.onEdit} eventsEnabled={!!props.onOpenEvent} nodesEnabled={!!props.onOpenNode}/></div>}
  </div>
}
function Evidence({data,lineId,worldId,follow,pending,eventsEnabled,nodesEnabled,onEdit,cancelNavigation}:{cancelNavigation:()=>void;onEdit:Props['onEdit'];data:TemporalProof;lineId:string;worldId:string;follow:(t:Target)=>void;
  pending:boolean;eventsEnabled:boolean;nodesEnabled:boolean}){
  const graph=data.graph
  const [panel,setPanel]=useState<Panel>('actual'),[selected,select]=useState(''),[workId,chooseWork]=useState(data.workId)
  const [limit,setLimit]=useState(50)
  const line=graph.timelines.find(l=>l.id===lineId)
  const worlds=new Map(graph.worlds.map(w=>[w.id,w.name])),tracks=new Map(graph.timelines.map(t=>[t.id,t]))
  const names=new Map(graph.events.map(e=>[e.id,e.title]))
  const event=(id:string)=>names.get(id)??'来源事件已归档'
  const onLine=(id:string)=>graph.eventTimes.some(t=>t.eventId===id&&t.timelineId===lineId)
  const match=(id:string)=>!selected||selected===id
  const route=(id:string)=>{const t=tracks.get(id);return t?[worlds.get(t.worldId),t.name].join(' / '):'未定位时间线'}
  const archived=new Set(graph.events.filter(e=>e.archived).map(e=>e.id))
  const open=(id:string)=>eventsEnabled&&!archived.has(id)&&<button type="button" disabled={pending} onClick={()=>follow({kind:'event',id})}>打开事件 {event(id)}</button>
  function page<T,>(rows:T[],render:(r:T,i:number)=>React.ReactNode,empty:string){
    return rows.length?<>{rows.slice(0,limit).map(render)}{rows.length>limit&&<button type="button" onClick={()=>setLimit(n=>n+50)}>再显示 50 条（余 {rows.length-limit} 条）</button>}</>:<p>{empty}</p>
  }
  const timeRows=graph.eventTimes.filter(t=>t.timelineId===lineId&&match(t.eventId))
  const groups=new Map<string,typeof timeRows>()
  for(const t of timeRows){
    const group=t.coordinateReadOnly||t.precision!=='exact'||t.start===null?'unplaced':t.calendarId??'local'
    const list=groups.get(group)??[];list.push(t);groups.set(group,list)
  }
  const findings=useMemo(()=>diagnose(graph,lineId,selected||undefined),[graph,lineId,selected])
  const works=data.presentations.filter(p=>p.workId===workId&&match(p.eventId))
  const rules=(graph.rules??[]).filter(r=>r.scope==='project'||r.lineId===lineId||r.worldId&&r.worldId===worldId)
  const sourceIds=(label:string,ids:string[])=><details><summary>{label}</summary>{ids.map((id,i)=><code key={i}>{id}</code>)}</details>
  return <>
    <div className="tl-proof-toolbar"><label>跟踪事件<select aria-label="跟踪事件" value={selected} onChange={e=>{cancelNavigation();select(e.target.value);setLimit(50)}}>
      <option value="">全部事件</option>{graph.events.map(e=><option key={e.id} value={e.id}>{e.title} · {e.id.slice(-6)}</option>)}</select></label>
    {panel==='narrative'&&<label>呈现作品<select aria-label="呈现作品" value={workId} onChange={e=>{cancelNavigation();chooseWork(e.target.value);setLimit(50)}}>
      {data.works.map(w=><option key={w.id} value={w.id}>{w.name}</option>)}</select></label>}</div>
    <nav aria-label="核对维度">{(Object.keys(panels) as Panel[]).map(k=><button key={k} type="button" aria-pressed={panel===k} onClick={()=>{cancelNavigation();setPanel(k);setLimit(50)}}>{panels[k]}</button>)}</nav>
    <section aria-label={panels[panel]}>
    {panel==='compare'&&<PositionComparison key={JSON.stringify([data.projectId,lineId,selected])}
      graph={graph} lineId={lineId} anchor={selected} pending={pending} cancel={cancelNavigation}
      follow={(id,verify)=>follow({kind:'time',id,verify})}/>}
    {panel==='actual'&&<><h4>{line?route(lineId):'尚未选择时间线'}</h4>
      {groups.size===0&&<p>此线上没有匹配的实际时位。</p>}
      {Array.from(groups,([id,rows])=><div key={id}><h5>{id==='unplaced'?'未确定坐标':calendarName(graph,id==='local'?null:id)}</h5>
        {page(id==='unplaced'?rows:[...rows].sort((a,b)=>a.start!-b.start!),(t)=><article key={t.id}><strong>{event(t.eventId)}</strong>
        <p>{[coordinates(t),t.localTimeLabel,t.coordinateReadOnly?'扩展历法 · 只读':precisions[t.precision]].filter(Boolean).join(' · ')}</p>
        {open(t.eventId)} {!t.coordinateReadOnly&&<button type="button" disabled={pending} onClick={()=>follow({kind:'time',id:t.id})}>编辑时位</button>}
        {sourceIds('时位与事件 ID',[t.id,t.eventId])}</article>,'')}</div>)}
      {page(graph.timeRelations.filter(r=>(r.timelineId===lineId||r.timelineId===null)&&(match(r.sourceEventId)||match(r.targetEventId))),r=><article key={r.id}>
        <strong>{event(r.sourceEventId)} {relationTypes[r.relationType]} {event(r.targetEventId)}</strong><p>{r.timelineId?route(r.timelineId):'项目级时间关系'}</p>
        <button type="button" disabled={pending} onClick={()=>follow({kind:'relation',id:r.id})}>编辑时间关系</button></article>,'此范围未登记时间关系。')}</>}
    {panel==='narrative'&&<><h4>作品中的揭示顺序</h4><p>同一顺序号表示并列。事件可在同一部作品中多次呈现。</p>
      {page(works,p=><article key={p.id}><strong>顺序 {p.reveal} · {event(p.eventId)}</strong><p>{p.node} · {p.kind}{p.viewpoint?' · 视角 '+p.viewpoint:''}</p>
        {p.description&&<p>{p.description}</p>}{open(p.eventId)} {nodesEnabled&&<button type="button" disabled={pending}
           onClick={()=>follow({kind:'node',id:p.id,nodeId:p.nodeId,workId:p.workId,eventId:p.eventId})}>打开呈现节点 {p.node}</button>}
        {sourceIds('呈现与作品引用 ID',[p.id,p.linkId,p.nodeId])}</article>,'该作品还没有匹配的事件呈现。')}</>}
    {panel==='causal'&&<><h4>项目事件关系</h4>{page(data.causalEdges.filter(e=>match(e.from)||match(e.to)),e=><article key={e.id}>
      <strong>{event(e.from)} → {event(e.to)}</strong><p>{e.kind} · {e.canonical?'正典':'非正典'}</p>{e.description&&<p>{e.description}</p>}
      {open(e.from)} {open(e.to)}{sourceIds('事件关系 ID',[e.id])}</article>,'没有匹配的事件关系。')}</>}
    {panel==='loops'&&<><h4>登记的时空转移</h4>{page(graph.transfers.filter(t=>match(t.triggerEventId)&&(t.sourceTimelineId===lineId||t.targetTimelineId===lineId)),t=><article key={t.id}>
      <strong>{route(t.sourceTimelineId)} → {route(t.targetTimelineId)}</strong><p>{t.transferType} · 触发事件 {event(t.triggerEventId)}</p>
      {open(t.triggerEventId)}{sourceIds('转移与端点时位 ID',[t.id,...[t.sourceEventTimeId,t.targetEventTimeId].filter((v):v is string=>v!==null)])}</article>,'此线没有匹配的转移。')}
      <h4>作者登记的闭环</h4>{page(graph.loops.filter(l=>!selected||l.events.some(e=>match(e.eventId))),l=>{
        const detail=data.loopDetails.find(d=>d.id===l.id)
        return <article key={l.id}><strong>{l.name} · {loopTypes[l.loopType]}</strong>
        <p>一致性 {label(l.consistencyStatus??'unresolved')} · 起源 {label(l.originStatus??'unresolved')}</p>{detail&&detail.rules!=='{}'&&<details><summary>闭环规则</summary><pre>{detail.rules}</pre></details>}<p>{l.description}</p>
        <ol>{l.events.map((e,i)=><li key={i}>{event(e.eventId)} · {e.role} {open(e.eventId)}</li>)}</ol>
        <button type="button" disabled={pending} onClick={()=>follow({kind:'loop',id:l.id})}>编辑闭环</button>{sourceIds('闭环 ID',[l.id])}</article>
      },'项目中没有匹配的闭环。')}</>}
    {panel==='checks'&&<><h4>{route(lineId)} · 顺序约束</h4>
      <p>每组相互可达的先后标注展示一条闭合路径。选择事件可查看经过它的路径。时间旅行、正反向因果和作者标记的闭环可独立存在。</p>
      {page(findings,(f,index)=><article key={index} className={'tl-finding '+f.kind}><strong>{f.kind==='conflict'?'已证矛盾':'待核实'} · {f.message}</strong>
        <p>{f.events.map(event).join(' → ')}</p>{[...new Set(f.events)].map(id=><span key={id}>{open(id)} </span>)}
        {f.relations.map(id=><button key={id} type="button" disabled={pending} onClick={()=>follow({kind:'relation',id})}>核对标注 {id.slice(-6)}</button>)}
        {f.positions.map(id=><button key={id} type="button" disabled={pending} onClick={()=>follow({kind:'time',id})}>核对时位 {id.slice(-6)}</button>)}
        {sourceIds('证据 ID',[...f.relations,...f.positions])}</article>,'当前范围未发现直接标注冲突或严格先后成环。')}
      <IndirectOrderPanel key={JSON.stringify([lineId,selected])} graph={graph} anchor={selected} lineId={lineId} pending={pending}
        eventsEnabled={eventsEnabled} cancel={cancelNavigation} follow={(kind,id,verify)=>follow({kind,id,verify})}/></>}
    {panel==='calendars'&&<><h4>{worlds.get(worldId)??'项目'}的历法定义</h4>
      <button type="button" onClick={()=>onEdit({kind:'putCalendar',calendar:{id:crypto.randomUUID(),name:'',worldId:worldId||null,status:'active',
        schemaVersion:1,epoch:'{}',units:'{}',conversion:'{}'}})}>添加历法</button>
      {page((graph.calendars??[]).filter(c=>!c.worldId||c.worldId===worldId),c=><article key={c.id}><strong>{c.name}</strong>
        <p>{c.worldId?worlds.get(c.worldId):'项目通用'} · {label(c.status??'active')}</p>
        {completeCalendar(c)&&<><dl>{([['纪元',c.epoch,'未定义纪元'],['单位',c.units,'未定义单位'],['换算',c.conversion,'未提供换算规则']] as const).map(([term,raw,empty])=>
          <div key={term}><dt>{term}</dt><dd><pre>{term==='换算'?conversionText(raw,empty):calendarText(raw,empty)}</pre></dd></div>)}</dl>
          {c.schemaVersion===1?<><button type="button" disabled={pending} onClick={()=>follow({kind:'calendar',id:c.id})}>编辑历法 {c.name}</button>
            <button type="button" disabled={pending} onClick={()=>follow({kind:'copyCalendar',id:c.id})}>复制为新历法</button></>:<small>扩展版本 {c.schemaVersion} · 只读</small>}</>}
        {sourceIds('历法 ID',[c.id])}</article>,'此范围还没有历法。')}</>}
    {panel==='rules'&&<><h4>{line?route(lineId):'项目'}登记的规则</h4><button type="button" onClick={()=>onEdit({kind:'putTemporalRule',rule:{id:crypto.randomUUID(),scope:line?'timeline':'project',lineId:line?.id??null,
      worldId:null,status:'draft',name:'',priority:0,schemaVersion:1,description:'',conditions:'{}',consequences:'{}'}})}>添加时空规则</button>{page(rules,r=><article key={r.id}><strong>{r.name}</strong><p>{r.scope==='project'?'项目':r.scope==='world'?'世界':'时间线'} · {label(r.status)} · 优先级 {r.priority}</p>
      {r.description&&<p>{r.description}</p>}{(r.conditions!=='{}'||r.consequences!=='{}')&&<details><summary>已登记条件与结果</summary><p>条件</p><pre>{r.conditions}</pre><p>结果</p><pre>{r.consequences}</pre></details>}
      {r.schemaVersion===1?<button type="button" disabled={pending} onClick={()=>follow({kind:'rule',id:r.id})}>编辑规则 {r.name}</button>:<small>扩展版本 {r.schemaVersion} · 只读</small>}{sourceIds('规则 ID',[r.id])}</article>,'该范围还没有登记时空规则。')}</>}
    {selected&&!onLine(selected)&&panel==='actual'&&<p>所选事件在本时间线上尚未定位。</p>}
    </section></>
}
