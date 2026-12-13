import { invoke } from '@tauri-apps/api/core'
import { useEffect, useRef, useState } from 'react'
import type { DiagnosticLocation } from '../narrativeDiagnostics/types'
import { CurveChart, type ChartProps } from './CurveChart'
import { curveError, type CurveView } from './curveApi'

type FactKind='eventPresentation'|'sceneCharacter'|'stateChange'
interface Fact {
  kind:FactKind; id:string; nodeId:string; nodeTitle:string; title:string; detail:string
  eventId:string|null; characterId:string|null; personName:string|null; presentationId:string|null
}
interface Arc {id:string;characterId:string;personName:string;arcType:string;version:number;initialState:string;finalState:string;transformationDirection:string}
interface Sample {archived:boolean;nodeId:string;title:string;pointId:string|null;items:Fact[]}
interface Evidence {
  projectId:string;documentId:string;workId:string;seriesId:string;characterId:string|null;curveRevision:number;structureRevision:number
  people:{id:string;name:string}[];samples:Sample[];arcs:Arc[]
}
export interface CurveOrigin {seriesId:string;nodeId:string;pointId:string|null;characterId:string|null}
export type OpenCurveEvidence=(target:DiagnosticLocation,confirm:()=>Promise<DiagnosticLocation|null>,origin:CurveOrigin)=>Promise<void>
function evidenceError(cause:unknown){
  const code=cause instanceof Error?cause.message:String(cause)
  if(code==='MIGRATION_SQL_FAILED')return '无法读取采样证据，请重新核对项目记录。'
  if(code==='TARGET_NOT_FOUND')return '所选作品、曲线或人物已不可用。'
  return curveError(cause)
}
const kinds:Record<FactKind,string>={eventPresentation:'事件呈现',sceneCharacter:'明确出场',stateChange:'事件触发的状态变化'}
function same(a:Fact,b:Fact) {
  return a.kind===b.kind && a.id===b.id && a.nodeId===b.nodeId && a.eventId===b.eventId &&
    a.title===b.title && a.detail===b.detail && a.nodeTitle===b.nodeTitle && a.personName===b.personName &&
    a.presentationId===b.presentationId && a.characterId===b.characterId
}
function source(projectId:string,workId:string,f:Fact):DiagnosticLocation {
  return {projectId,workId,archived:false,kind:f.kind,id:f.id,nodeId:f.nodeId,
    eventId:f.eventId??undefined,characterId:f.characterId??undefined}
}

export function CurveEvidence({view,locked,onOpen,onReload,initialNodeId,focusNodeId,origin,...chart}:ChartProps & {
  view:CurveView;locked:boolean;onReload:()=>void;origin?:CurveOrigin;onOpen?:OpenCurveEvidence;initialNodeId?:string;focusNodeId?:string
}) {
  const [open,toggle]=useState(!!origin),[character,selectPerson]=useState(origin?.characterId??''),[node,selectNode]=useState(origin?.nodeId??initialNodeId??'')
  const [loaded,setEvidence]=useState<Evidence>(),[error,setError]=useState(''),[attempt,retry]=useState(0),[checking,setChecking]=useState(false)
  const ticket=useRef(0),guard=useRef(locked)
  guard.current=locked
  const {projectId,documentId,workId}=view, seriesId=chart.series.id
  const evidence=open && loaded?.seriesId===seriesId && loaded.characterId===(character||null) ? loaded : undefined
  async function read() {
    const data=await invoke<Evidence>('read_curve_evidence',{projectId,documentId,workId,seriesId,characterId:character||null})
    if(data.projectId!==projectId||data.documentId!==documentId||data.workId!==workId||data.seriesId!==seriesId||
       data.characterId!==(character||null))throw new Error('无法核对当前作品、曲线系列或人物。')
    if(data.curveRevision!==view.revision||
      data.samples.length!==chart.analysis.samples.length || data.samples.some((s,i)=>
        s.nodeId!==chart.analysis.samples[i].nodeId||s.title!==chart.analysis.samples[i].title||s.pointId!==(chart.analysis.samples[i].point?.id??null)))
      throw new Error('曲线或采样节点已经变化，请刷新曲线后重新核对。')
    return data
  }
  useEffect(()=>{
    const t=++ticket.current
    setEvidence(undefined);setError('');setChecking(false)
    if(open)read().then(data=>{if(t===ticket.current){setEvidence(data);selectNode(prev=>data.samples.some(s=>s.nodeId===prev)?prev:data.samples[0]?.nodeId??'')}})
      .catch(e=>{if(t===ticket.current)setError(evidenceError(e))})
    return ()=>{++ticket.current}
  },[open,projectId,documentId,workId,seriesId,character,attempt,view.revision,view.structureRevision])
  const sample=evidence?.samples.find(s=>s.nodeId===node)
  const disabled=locked||checking
  useEffect(()=>{if(focusNodeId){++ticket.current;selectNode(focusNodeId);toggle(true);setChecking(false);retry(v=>v+1)}},[focusNodeId,seriesId])
  function refresh(){
    ++ticket.current
    retry(v=>v+1)
  }
  function changeNode(id:string){++ticket.current;selectNode(id);setError('');setChecking(false)}
  async function go(target:DiagnosticLocation,exists:(fresh:Evidence)=>boolean) {
    if(!onOpen||disabled||!sample)return
    const t=++ticket.current
    setChecking(true);setError('')
    const confirm=async()=>{
      if(t!==ticket.current||guard.current)return null
      const fresh=await read()
      if(t!==ticket.current||guard.current)return null
      setEvidence(fresh)
      if(!exists(fresh)){setError('这条证据或它与采样点的关联已变化，请核对最新记录。');return null}
      return target
    }
    try{if(await confirm())await onOpen(target,confirm,{seriesId,nodeId:sample.nodeId,pointId:sample.pointId,characterId:character||null})}catch(e){if(t===ticket.current)setError(evidenceError(e))}
    finally{if(t===ticket.current)setChecking(false)}
  }
  function openFact(f:Fact, destination:'record'|'node') {
    const target:DiagnosticLocation=destination==='record' ? source(projectId,workId,f) :
      {kind:'node',id:f.nodeId,nodeId:f.nodeId,projectId,workId,archived:false}
    void go(target,next=>next.samples.some(s=>s.nodeId===node && s.items.some(other=>same(f,other))))
  }
  const names=new Set<string>(),repeated=new Set<string>()
  for(const person of evidence?.people??[]){if(names.has(person.name))repeated.add(person.name);names.add(person.name)}
  const arcPeople=new Set(evidence?.arcs.map(a=>a.characterId)??[])
  const markers=evidence?.samples.map(slot=>{
    return {nodeId:slot.nodeId,title:slot.title,selected:slot.nodeId===node,lanes:[
      slot.items.some(f=>f.kind==='eventPresentation'),slot.items.some(f=>f.kind==='sceneCharacter'),
      slot.items.some(f=>f.kind==='stateChange'),slot.items.some(f=>f.characterId!==null && arcPeople.has(f.characterId)),
    ]}
  })
  function arcRow(a:Arc){
    const linked=sample?.items.some(i=>i.characterId===a.characterId)
    return <article key={a.id} data-evidence-kind="characterArc" data-evidence-id={a.id}><h4>{a.personName} · {a.arcType}</h4>
      <small>作品弧光 · 版本 {a.version}{linked?' · 本采样有人物证据':''}</small>
      <dl><dt>初始状态</dt><dd>{a.initialState||'未填写'}</dd><dt>转变方向</dt><dd>{a.transformationDirection||'未填写'}</dd><dt>最终状态</dt><dd>{a.finalState||'未填写'}</dd></dl>
      {onOpen && <button type="button" disabled={disabled} onClick={()=>void go({projectId,workId,archived:false,kind:'characterArc',id:a.id,characterId:a.characterId},next=>next.arcs.some(other=>other.id===a.id&&other.characterId===a.characterId&&other.version===a.version))}>打开作品弧光</button>}
    </article>
  }
  return <>
    <button className="curve-evidence-toggle" type="button" aria-pressed={open} disabled={locked} onClick={()=>{++ticket.current;toggle(v=>!v)}}>人物与事件证据</button>
    <CurveChart {...chart} markers={markers} onMarker={locked?undefined:changeNode}/>
    {open && <section className="curve-evidence" aria-label="采样证据">
      <header><h3>采样证据</h3><button type="button" disabled={locked} onClick={refresh}>刷新证据</button></header>
      {error && <div role="alert"><p>{error}</p><button type="button" disabled={locked} onClick={()=>{onReload();refresh()}}>重新读取曲线与证据</button></div>}
      {character && !evidence && error && <button type="button" onClick={()=>selectPerson('')}>查看全部人物</button>}
      {!evidence && !error && <p role="status">正在核对场景记录…</p>}
      {evidence && <><div className="curve-evidence-controls">
        <label>叠层人物<select aria-label="叠层人物" value={character} disabled={disabled} onChange={e=>selectPerson(e.target.value)}>
          <option value="">全部人物与事件</option>{evidence.people.map(p=><option key={p.id} value={p.id}>{p.name}{repeated.has(p.name)?' · '+p.id:''}</option>)}
        </select></label>
        <label>证据采样节点<select aria-label="证据采样节点" value={sample?.nodeId??''} disabled={disabled||!evidence.samples.length} onChange={e=>changeNode(e.target.value)}>
          {!evidence.samples.length&&<option value="">尚无采样节点</option>}
          {evidence.samples.map((s,i)=><option key={s.nodeId} value={s.nodeId}>{i+1} · {s.title}{s.archived?' · 已归档':''}（{s.items.length} 条关联）</option>)}
        </select></label></div>
        {sample && <><h4>{sample.title}</h4>{sample.archived && <p>该节点保留在原曲线采样序列中，现已归档。</p>}<p>{sample.pointId?'此采样已保存评分。':'此采样尚无评分。'}下属场景的记录保留实际来源节点。同一事件多次呈现时，按呈现记录分别列出关联。</p>
          {!sample.items.length&&<p>当前条件下没有登记的场景事实。</p>}
          {sample.items.map(f=><article key={JSON.stringify([f.kind,f.id,f.presentationId])} data-evidence-kind={f.kind} data-evidence-id={f.id} data-source-node-id={f.nodeId} data-presentation-id={f.presentationId??undefined}>
            <small>{kinds[f.kind]} · 来源节点 {f.nodeTitle}</small><h4>{f.title}</h4>
            {f.personName&&<p>{f.kind==='eventPresentation'?'呈现视角':'人物'} · {f.personName}</p>}
            {f.detail&&<p>{f.detail}</p>}{onOpen&&<div><button type="button" disabled={disabled}
              onClick={()=>openFact(f,'record')}>打开证据</button>
              <button type="button" disabled={disabled} onClick={()=>openFact(f,'node')}>定位来源节点</button></div>}
            <details><summary>来源标识</summary><code>{f.id}</code>{f.presentationId&&f.presentationId!==f.id&&<p>呈现记录 <code>{f.presentationId}</code></p>}</details>
          </article>)}</>}
        <section aria-label="作品弧光参照"><h4>作品弧光参照</h4><p>弧光描述整部作品的人物变化。图中只标记该人物有实际证据的采样位置。</p>
          {evidence.arcs.length?evidence.arcs.map(arcRow):<p>当前作品与所选人物没有已登记的弧光。</p>}</section>
      </>}
    </section>}
  </>
}
