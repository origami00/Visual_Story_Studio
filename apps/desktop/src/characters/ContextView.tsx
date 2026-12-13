import { useEffect, useRef, useState } from 'react'
import {loopTypes,relationTypes} from '../timelines/types'
import { profileLabels } from './types'
import { displayValue } from '../arcs/model'
import { describeTime, hasSource, relationAt, stateAt, type PersonalContext,type ContextTarget } from './context'
import type { Character, Work } from './types'
import type { Intent } from './editorFields'

type Loader=(project:string,person:string)=>Promise<PersonalContext>
function Source({name,id,links=[]}:{name:string;id:string;links?:[string,string|null][]}){
  return <details className="cast-source"><summary>查看{name}来源</summary><dl>
    {[[name,id],...links].map(([label,value],i)=>value?<div key={i}><dt>{label}</dt><dd><code>{value}</code></dd></div>:null)}
  </dl></details>
}

export function ContextView({person,works,captions,initialWorkId,snapshot,load,edit,onTarget}:{
  person:Character;works:readonly Work[];captions:ReadonlyMap<string,string>;initialWorkId:string|null;snapshot:string;load:Loader;onTarget?:(target:ContextTarget)=>void;edit?:(intent:Intent)=>void
}){
  const [data,setData]=useState<PersonalContext>()
  const [error,setError]=useState('')
  const [reload,refresh]=useState(0)
  const openRequest=useRef(0)
  useEffect(()=>{
    let active=true
    setError('');setData(undefined)
    load(person.projectId,person.id).then(result=>{
      if(result.projectId!==person.projectId||result.characterId!==person.id)throw Error('人物来源身份不一致。')
      if(active)setData(result)
    }).catch(reason=>{if(active)setError(String(reason))})
    return ()=>{active=false;openRequest.current++}
  },[person.projectId,person.id,snapshot,load,reload])
  async function inspect(target:ContextTarget) {
    const key=++openRequest.current
    try {
      const fresh=await load(person.projectId,person.id)
      if(key!==openRequest.current)return
      if(fresh.projectId!==person.projectId||!hasSource(fresh,target))throw Error('人物来源已变化，请重读轨迹。')
      onTarget?.(target)
    }catch(reason){if(key===openRequest.current)setError(String(reason))}
  }
  if(error)return <p role="alert">{error} <button type="button" onClick={()=>refresh(v=>v+1)}>重读轨迹</button></p>
  if(!data||data.characterId!==person.id||data.projectId!==person.projectId)return <p role="status">正在读取人物时空记录…</p>
  return <Track data={data} person={person} works={works} captions={captions} initialWorkId={initialWorkId} edit={edit} onTarget={onTarget?inspect:undefined}/>
}

function Track({data,person,works,captions,initialWorkId,edit,onTarget}:{data:PersonalContext;person:Character;works:readonly Work[];captions:ReadonlyMap<string,string>;initialWorkId:string|null;onTarget?:(target:ContextTarget)=>void;edit?:(intent:Intent)=>void}){
  const [work,setWork]=useState(initialWorkId??'')
  const [line,setLine]=useState('')
  const [position,setPosition]=useState('')
  const inWork=(id:string)=>!work||id===work
  const events=new Map(data.events.map(e=>[e.id,e]))
  const used=(id:string|null)=>!!id&&(!work||!!events.get(id)?.uses.some(use=>use.workId===work))
  const title=(id:string|null)=>id?(events.get(id)?.title??'已不可用事件'):'未指定'
  const times=new Map(data.times.map(p=>[p.id,p]))
  const scopeTimes=data.times.filter(t=>used(t.eventId))
  const lines=new Map(scopeTimes.map(t=>[t.timelineId,t.world+' / '+t.timeline]))
  for(const transfer of data.transfers.filter(t=>used(t.eventId))){
    lines.set(transfer.fromLineId,transfer.fromWorld+' / '+transfer.fromLine)
    lines.set(transfer.toLineId,transfer.toWorld+' / '+transfer.toLine)
  }
  const lineId=lines.has(line)?line:''
  const options=scopeTimes.filter(t=>lineId===t.timelineId)
  const at=options.find(t=>t.id===position)
  const eventOnLine=(id:string)=>!lineId||scopeTimes.some(t=>t.eventId===id&&t.timelineId===lineId)
  const changes=data.changes.filter(c=>used(c.eventId)&&(!lineId||!c.timeId||times.get(c.timeId)?.timelineId===lineId))
  const states=new Map(changes.map(c=>[c.stateId,c.state]))
  const relevant=data.relations.filter(r=>!work||used(r.startEvent)||used(r.endEvent))
  const cards=data.cards.filter(c=>inWork(c.workId))
  const transfers=data.transfers.filter(t=>used(t.eventId)&&(!lineId||[t.fromLineId,t.toLineId].includes(lineId)))
  const views=data.viewpoints.filter(p=>inWork(p.workId)&&eventOnLine(p.eventId))
  const protagonists=data.protagonists.filter(p=>used(p.eventId)&&eventOnLine(p.eventId))
  const appearances=data.appearances.filter(p=>inWork(p.workId))
  const arcs=data.arcs.filter(a=>inWork(a.workId))
  const ordering=data.timeRelations.filter(r=>(!lineId||!r.line||lineId===r.line)&&(used(r.from)||used(r.to)))
  const loopInfo=data.loops.filter(l=>used(l.eventId)&&eventOnLine(l.eventId))
  return <section className="cast-track" aria-label="人物时空轨迹">
    <h3>人物时空轨迹</h3>
    <div className="cast-track-filters">
      <label>作品范围<select aria-label="轨迹作品" value={work} onChange={e=>{setWork(e.target.value);setLine('');setPosition('')}}>
        <option value="">整个项目</option>{works.map(w=><option key={w.id} value={w.id}>{w.title}{w.archived?'（归档）':''}</option>)}
      </select></label>
      <label>世界与时间线<select aria-label="轨迹世界与时间线" value={lineId} onChange={e=>{setLine(e.target.value);setPosition('')}}>
        <option value="">全部时间线</option>{Array.from(lines,([id,name])=><option key={id} value={id}>{name}</option>)}
      </select></label>
      <label>观察时位<select aria-label="人物观察时位" disabled={!lineId} value={at?.id??''} onChange={e=>setPosition(e.target.value)}>
        <option value="">选择事件时位</option>{options.map(t=><option key={t.id} value={t.id}>{title(t.eventId)} · {describeTime(t)}</option>)}
      </select></label>
    </div>
    <h3>{person.name} · 作品身份</h3>
    {cards.length?cards.map(c=><article key={c.id}><strong>{c.work} · {c.displayName||person.name}</strong>
      <small>{c.role}{c.active?'':' · 归档'}</small>{c.description&&<p>{c.description}</p>}
      {Object.entries(c.profile).map(([k,v])=><p key={k}>{profileLabels[k as keyof typeof profileLabels]} · {v}</p>)}
      <Source name="作品局部卡" id={c.id} links={[['规范人物',person.id],['作品',c.workId]]}/>
      {edit&&c.active&&<button type="button" onClick={()=>edit({type:'assignWork',id:person.id,workId:c.workId})}>编辑此作人物卡</button>}
    </article>):<p>此范围没有作品局部卡。</p>}
    {lineId&&data.cyclicOrderLines.includes(lineId)&&<p>该线已登记的先后关系形成循环，跨时位次序未确定。</p>}
    <h3>状态事实</h3>
    {at&&states.size>0&&<small>截至观察时位，本线最近可确认的变化后值</small>}
    {at&&Array.from(states,([id,name])=>{
      const result=stateAt(data,data.changes.filter(c=>c.stateId===id),at)
      return <div key={id} className="cast-asof"><strong>{name}</strong><span>{result.change?displayValue(result.change.after):'未确定 · '+result.reason}</span>
        {result.change&&<small>依据 {title(result.change.eventId)}</small>}</div>
    })}
    {changes.map(c=>{const t=c.timeId?times.get(c.timeId):undefined
      return <article key={c.id}><strong>{c.state} · {displayValue(c.before)} → {displayValue(c.after)}</strong>
        <small>{title(c.eventId)} · {t?describeTime(t):'生效时位未确定'}</small>
        {c.description&&<p>{c.description}</p>}
        {onTarget&&<div className="cast-track-actions">
          {!person.archived&&<button type="button" aria-label={'打开状态定义 '+c.state} onClick={()=>onTarget({kind:'state',id:c.stateId,personId:person.id})}>打开状态定义</button>}
          {!events.get(c.eventId)?.archived&&<button type="button" aria-label={'打开来源事件 '+title(c.eventId)} onClick={()=>onTarget({kind:'event',id:c.eventId,personId:person.id})}>打开来源事件</button>}
        </div>}
        <Source name="状态变化" id={c.id} links={[['状态定义',c.stateId],['事件',c.eventId],['生效时位',c.timeId],['转移',c.transferId]]}/>
      </article>})}
    {!changes.length&&<p>此范围没有状态变化。</p>}
    <h3>关系有效期</h3>
    {relevant.map(r=><article key={r.id}><strong>{captions.get(r.fromId)??r.from} → {captions.get(r.toId)??r.to} · {r.type}</strong>
      <small>{title(r.startEvent)}（含）至 {title(r.endEvent)}（不含）</small>
      <p>{at?'观察时位：'+relationAt(data,r,at):'登记状态：'+(r.status==='ended'?'已结束':'开放')}</p>
      <Source name="人物关系" id={r.id} links={[['起点人物',r.fromId],['终点人物',r.toId],['起点事件',r.startEvent],['终点事件',r.endEvent]]}/>
      {edit&&r.status==='active'&&<button type="button" onClick={()=>edit({type:'endRelation',id:person.id,relationId:r.id})}>结束这段关系</button>}
    </article>)}
    {!relevant.length&&<p>此范围没有可追溯的关系边界。</p>}
    <h3>转移与时间关系</h3>
    {transfers.map(t=><article key={t.id}><strong>{t.fromWorld} / {t.fromLine} → {t.toWorld} / {t.toLine}</strong>
      <small>{title(t.eventId)} · {t.type} · 状态变化明确绑定</small>{t.description&&<p>{t.description}</p>}
      <Source name="时空转移" id={t.id} links={[['触发事件',t.eventId],['源时位',t.fromTimeId],['目标时位',t.toTimeId]]}/>
    </article>)}
    {loopInfo.map((l,i)=><article key={l.id+l.eventId+i}><strong>{l.name} · {title(l.eventId)}</strong>
      <small>事件是闭环成员 · {loopTypes[l.kind as keyof typeof loopTypes]??l.kind} / {l.status==='unresolved'?'未确定':l.status}</small><Source name="闭环" id={l.id} links={[['成员事件',l.eventId]]}/></article>)}
    {ordering.map(r=><article key={r.id}><strong>{title(r.from)} · {relationTypes[r.kind as keyof typeof relationTypes]??r.kind} · {title(r.to)}</strong>
      <small>{r.line?(lines.get(r.line)??'指定时间线'):'项目时序记录'}</small><Source name="时间关系" id={r.id} links={[[ '起点事件',r.from],['终点事件',r.to]]}/></article>)}
    {!transfers.length&&!loopInfo.length&&!ordering.length&&<p>没有明确绑定的转移或相关事件闭环。</p>}
    <h3>出场与叙事来源</h3>
    {appearances.map(p=><article key={p.id}><strong>{p.node} · 节点出场</strong>
      <small>{p.work}{p.archived?' · 已归档':''} · 故事时位未确定</small>{p.description&&<p>{p.description}</p>}
      {onTarget&&!p.archived&&<button type="button" onClick={()=>onTarget({kind:'node',id:p.nodeId,workId:p.workId,personId:person.id})}>打开出场节点</button>}
      <Source name="节点出场" id={p.id} links={[['故事节点',p.nodeId],['作品',p.workId],['局部卡',p.cardId]]}/></article>)}
    {views.map(p=><article key={p.id}><strong>{title(p.eventId)} · 叙事视角</strong><small>{p.work} / {p.node} · 呈现次序 {p.revealOrder}</small>
      <Source name="事件呈现" id={p.id} links={[['事件',p.eventId],['节点',p.nodeId],['作品',p.workId]]}/></article>)}
    {protagonists.map(p=><article key={p.eventId}><strong>{title(p.eventId)} · 激励事件主角</strong><p>{p.description||p.disruption}</p><Source name="激励事件" id={p.eventId}/></article>)}
    {!appearances.length&&!views.length&&!protagonists.length&&<p>此范围没有出场、视角或激励事件主角记录。</p>}
    {!!arcs.length&&<><h3>作品弧光</h3>{arcs.map(a=><article key={a.id}><strong>{a.work} · {a.type}</strong><small>{a.initial} → {a.final}</small>
      <Source name="人物弧光" id={a.id} links={[['作品',a.workId]]}/></article>)}</>}
  </section>
}
