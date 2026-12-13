import { useEffect, useMemo, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { explain } from '../native'
import type { TargetType, UsageTarget } from './types'
import './trace.css'

const kinds = { entity: '设定实体', world: '世界', rule: '运行规则', event: '故事事件', proposal: '原始提案' } as const
export type TraceKind = keyof typeof kinds
interface Choice { id: string; title: string; revision: number; archived: boolean }
export interface TraceLocation { kind: TraceKind; id: string | null; versionId?:string }
interface Version {
  id: string; source: string; transactionId: string; revision: number | null
  proposalId: string | null; verified: boolean; createdAt: number; fields: string | null
}
interface Link {
  sourceId: string; label: string; detail: string; targetKind: TraceKind | TargetType; targetId: string
  title: string; workId: string | null; archived: boolean
}
interface Trace {
  projectId: string; documentId: string; kind: TraceKind; choices: Choice[]
  selectedId: string | null; current: string | null; versions: Version[]; links: Link[]
}
interface Props {
  initial?: TraceLocation
  projectId: string; documentId: string
  onOpen: (kind: TraceKind, id: string, stillSelected:()=>boolean) => Promise<void>
  onJump?: (target: UsageTarget, stillSelected:()=>boolean) => void
  canJump?: (target: UsageTarget) => boolean
}

const labels: Record<string, string> = {
  name:'名称', title:'标题', description:'说明', worldType:'世界类型', parentWorldId:'上级世界', worldId:'世界标识',
  entityType:'设定分类', metadata:'设定资料', attributes:'属性', sources:'信息来源', status:'状态', ruleScope:'适用范围',
  timelineId:'时间线标识', ruleSetId:'规则组', inheritanceMode:'继承方式', supersedesRuleId:'上层规则', priority:'优先级',
  conditions:'生效条件', consequences:'结果', conditionValues:'生效条件', consequenceValues:'结果', conflictStatus:'冲突状态', resolutionNote:'处理说明',
  eventCategory:'事件类别', category:'事件类别', narrativeFunctions:'叙事功能', importance:'重要性', stage:'提案状态',
  entityId:'修订对象', resolvedEntityId:'采用后的正式设定', baseRevision:'依据的版本', fields:'原始提交字段',
  createdAt:'提出时间', updatedAt:'最近状态变更', id:'记录标识', value:'值',
}
const stages: Record<string,string>={proposal:'草案',pending:'待确认',confirmed:'已采用',rejected:'已驳回'}
const commands:Record<string,string>={
  sealed:'已封存的正式版本','worldbook.save_world':'已提交的世界字段','worldbook.save_rule':'已提交的规则字段',
  'event_graph.edit':'已提交的事件字段','worldbook.propose':'提交原始提案','worldbook.request_review':'提交审核',
  'worldbook.confirm':'确认采用','worldbook.reject':'驳回提案',
}

const values:Record<string,string> = {
  main:'主世界',parallel:'平行世界',alternate:'另类世界',pocket:'口袋世界',custom:'自定义',project:'项目',world:'世界',timeline:'时间线',
  active:'启用',archived:'归档',draft:'草案',inherit:'继承',extend:'扩展',override:'覆盖',disable:'停用',clear:'无冲突',
  unresolved:'待处理',conflicted:'存在冲突',resolved:'已解决',
}
function structured(value:unknown):string {
  if(typeof value==='number' && (!Number.isFinite(value) || (Number.isInteger(value) && !Number.isSafeInteger(value)))) return '数值见完整字段原文'
  if(Array.isArray(value))return value.map(structured).join('、')
  if(value && typeof value==='object')return Object.entries(value).map(([k,v])=>(labels[k] ?? k)+'　'+structured(v)).join('\n')
  return String(value ?? '')
}

function fields(raw:string) {
  const data: Record<string,unknown> = JSON.parse(raw)
  return <><dl className="wb-trace-fields">{Object.entries(data).map(([key,value])=>{
    if (value == null || value === '' || (typeof value==='object' && !Object.keys(value).length)) return null
    const shown = typeof value==='object' ? structured(value) : key==='stage' ? stages[String(value)] ?? String(value) :
      (key==='createdAt'||key==='updatedAt') && typeof value==='number' ? new Date(value).toLocaleString() : ['status','worldType','ruleScope','inheritanceMode','conflictStatus'].includes(key) ? values[String(value)] ?? String(value) : structured(value)
    return <div key={key}><dt>{labels[key] ?? key}</dt><dd>{shown}</dd></div>
  })}</dl><details><summary>查看完整字段原文</summary><pre>{raw}</pre></details></>
}

function target(projectId:string, link:Link): UsageTarget {
  return {projectId, id:link.targetId, type:(link.targetKind==='event'?'storyEvent':link.targetKind) as TargetType,
    name:link.title,workId:link.workId,worldId:null,archived:link.archived}
}

function sameLink(a:Link,b:Link) {
  return a.sourceId===b.sourceId && a.label===b.label && a.targetId===b.targetId &&
    a.targetKind===b.targetKind && a.workId===b.workId && a.archived===b.archived
}

export function TraceDesk({initial,projectId,documentId,onOpen,onJump,canJump}:Props) {
  const [place,setPlace]=useState<TraceLocation>(initial ?? {kind:'entity',id:null})
  const [back,setBack]=useState<TraceLocation[]>([])
  const [trace,setTrace]=useState<Trace>()
  const [error,setError]=useState('')
  const [attempt,retry]=useState(0)
  const [checking,setChecking]=useState(false)
  const ticket=useRef(0)
  const selectedVersion=useRef<HTMLElement>(null)
  useEffect(()=>{
    if(trace && place.versionId) selectedVersion.current?.focus()
  },[trace,place.versionId])
  async function read(where:TraceLocation) {
    const next=await invoke<Trace>('worldbook_trace',{projectId,documentId,kind:where.kind,id:where.id})
    if(next.projectId!==projectId||next.documentId!==documentId||next.kind!==where.kind||
       (where.id!==null && next.selectedId!==where.id)||
       (next.selectedId!==null && !next.choices.some(c=>c.id===next.selectedId))) throw new Error('无法核对当前追溯对象。')
    return next
  }
  useEffect(()=>{
    const number=++ticket.current
    setTrace(undefined);setError('');setChecking(false)
    read(place).then(next=>{
      if(number!==ticket.current)return
      setTrace(next)
      if(place.versionId && !next.versions.some(v=>v.id===place.versionId && v.verified))setError('指定的封存版本无法核对。')
    }).catch(e=>{if(number===ticket.current)setError(explain(e))})
    return ()=>{++ticket.current}
  },[projectId,documentId,place,attempt])
  const duplicateTitles=useMemo(()=>{
    const seen=new Set<string>(), duplicates=new Set<string>()
    for(const item of trace?.choices ?? []){if(seen.has(item.title))duplicates.add(item.title);seen.add(item.title)}
    return duplicates
  },[trace])
  const choice=trace?.choices.find(c=>c.id===trace.selectedId)
  function navigate(next:TraceLocation, remember=true) {
    ++ticket.current
    if(remember && trace?.selectedId) setBack(prev=>[...prev,{kind:trace.kind,id:trace.selectedId}])
    setTrace(undefined);setPlace(next)
  }
  async function verify(run:(next:Trace,stillSelected:()=>boolean)=>void|Promise<void>) {
    if(!trace?.selectedId || checking)return
    const number=++ticket.current
    setChecking(true);setError('')
    try{
      const next=await read({kind:trace.kind,id:trace.selectedId})
      if(number!==ticket.current)return
      setTrace(next)
      await run(next,()=>number===ticket.current)
    }catch(cause){if(number===ticket.current)setError(explain(cause))}
    finally{if(number===ticket.current)setChecking(false)}
  }
  function follow(link:Link) {
    void verify((next,stillSelected)=>{
      const active=next.links.find(row=>sameLink(row,link))
      if(!active)throw new Error('引用已经变化，请重新核对来源。')
      if(active.targetKind in kinds)navigate({kind:active.targetKind as TraceKind,id:active.targetId})
      else if(!active.archived)onJump?.(target(projectId,active),stillSelected)
    })
  }
  const canOpen=(record:Trace)=>{
    const value=JSON.parse(record.current ?? '{}')
    if(record.kind==='proposal')return ['proposal','pending'].includes(value.stage)
    return !['event','rule'].includes(record.kind) || value.status==='active'
  }
  const live=trace && choice && !choice.archived && canOpen(trace)
  const eventTarget:UsageTarget|undefined=choice ? {id:choice.id,projectId,type:'storyEvent',name:choice.title,workId:null,worldId:null,archived:choice.archived} : undefined
  return <section className="wb-trace" aria-label="版本与来源">
    <header><h2>版本与来源</h2><div className="wb-trace-controls">
      <label>追溯类型<select aria-label="追溯类型" value={place.kind} onChange={e=>navigate({kind:e.target.value as TraceKind,id:null})}>
        {Object.entries(kinds).map(([key,name])=><option key={key} value={key}>{name}</option>)}
      </select></label>
      <label>追溯对象<select aria-label="追溯对象" disabled={!trace?.choices.length} value={trace?.selectedId ?? ''} onChange={e=>navigate({kind:place.kind,id:e.target.value})}>
        {!trace?.choices.length && <option value="">暂无对象</option>}
        {trace?.choices.map(c=><option key={c.id} value={c.id}>{c.title}{c.archived?'（已归档）':''}{duplicateTitles.has(c.title)?' · '+c.id:''}</option>)}
      </select></label>
      <button type="button" disabled={!back.length} onClick={()=>{const last=back.at(-1);if(last){setBack(back.slice(0,-1));navigate(last,false)}}}>返回上个对象</button>
      <button type="button" onClick={()=>retry(n=>n+1)}>刷新来源</button>
    </div></header>
    {error && <p role="alert" className="wb-notice">{error}</p>}
    {!trace && !error && <p role="status">正在核对项目记录…</p>}
    {trace && !choice && <p>项目尚无{kinds[place.kind]}记录。</p>}
    {trace && choice && trace.current && <div className="wb-trace-columns">
      <div><article className="wb-trace-current"><small>{trace.kind==='proposal'?'原始提案及审批状态':'当前档案'} · 记录版本 {choice.revision}{choice.archived?' · 已归档':''}</small>
        <h3>{choice.title}</h3><code>{choice.id}</code>
        {fields(trace.current)}
        {live && (trace.kind!=='event' || (onJump && eventTarget && (!canJump || canJump(eventTarget)))) &&
        <button type="button" disabled={checking} onClick={()=>void verify(async (next,stillSelected)=>{
          const fresh=next.choices.find(c=>c.id===choice.id)
          if(!fresh||fresh.archived||!canOpen(next))throw new Error('当前档案状态已变化，请核对最新记录。')
          if(next.kind==='event' && eventTarget)onJump?.(eventTarget,stillSelected)
          else await onOpen(next.kind,choice.id,stillSelected)
        })}>打开{trace.kind==='proposal'?'提案中心':'当前档案'}</button>}
      </article>
      <section aria-label="留存历史"><h3>留存历史</h3>
        {trace.versions.length===0 && <p>没有留存可核对的历史材料。</p>}
        {trace.versions.slice().reverse().map(v=><article key={v.id} tabIndex={-1} data-version-id={v.id}
          ref={v.id===place.versionId?selectedVersion:undefined}>
          <h4>{v.verified ? commands[v.source] ?? v.source : v.source==='sealed' ? '待核对的封存记录' : '待核对的操作记录'}{v.verified && v.revision!==null && ' · '+(v.source==='event_graph.edit'?'事件图版本 ':'版本 ')+v.revision}</h4>
          <small>{new Date(v.createdAt).toLocaleString()} · {v.verified ? (v.source==='sealed'?'快照校验通过':'事务回执已核对') : '未能核对来源'}</small>
          {v.verified && v.fields && fields(v.fields)}
          {v.source==='sealed' && v.proposalId && <button type="button" disabled={checking} onClick={()=>void verify(next=>{
            if(!next.versions.some(row=>row.id===v.id && row.verified && row.proposalId===v.proposalId)) throw new Error('版本与原始提案的对应关系已变化。')
            navigate({kind:'proposal',id:v.proposalId})
          })}>查看此版本原始提案</button>}
          <details><summary>事务标识</summary><code>{v.transactionId}</code></details>
        </article>)}
      </section></div>
      <aside aria-label="关联与引用"><h3>关联与引用</h3>
        {!trace.links.length && <p>没有登记与此对象直接相连的引用。</p>}
        {trace.links.map(link=><article key={JSON.stringify([link.label,link.sourceId,link.targetKind,link.targetId])}>
          <small>{link.label}</small><h4>{link.title}{link.archived?'（已归档）':''}</h4>{link.detail&&<p>{link.detail}</p>}
          <button type="button" disabled={checking || (!(link.targetKind in kinds) && (link.archived || !onJump || (canJump && !canJump(target(projectId,link)))))} onClick={()=>follow(link)}>
            {link.targetKind in kinds?'追溯对象':'定位引用'}</button>
          {link.label==='正式采用的设定' && trace.kind==='proposal' && <button type="button" disabled={checking} onClick={()=>void verify(async next=>{
            const checkingTicket=ticket.current
            if(!next.links.some(row=>sameLink(row,link))) throw new Error('正式采用的对象已变化。')
            const entity=await read({kind:'entity',id:link.targetId})
            if(checkingTicket!==ticket.current)return
            const versions=entity.versions.filter(row=>row.verified && row.proposalId===next.selectedId)
            if(versions.length!==1)throw new Error('没有可唯一核对的正式版本。')
            navigate({kind:'entity',id:link.targetId,versionId:versions[0].id})
          })}>定位采用版本</button>}
          <details><summary>来源标识</summary><code>{link.sourceId}</code></details>
        </article>)}
      </aside>
    </div>}
  </section>
}
