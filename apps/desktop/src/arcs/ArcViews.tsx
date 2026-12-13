import { useState } from 'react'
import { StoredArcReference } from './StoredArcReference'
import { Icon } from '../Icons'
import { arcFields, displayValue, eventName, timeName, transferName } from './model'
import { valueTypes, type ArcGraph, type ArcVersion, type CharacterState, type CharacterArc, type StateChange } from './types'

export function StateFacts({graph,state,changes,initialChangeId}:{
  graph:ArcGraph;state:CharacterState;changes:(StateChange & {createdAt:number})[];initialChangeId?:string
}){
  return <>
    {state.description && <p className="arc-prose">{state.description}</p>}
    <div className="arc-definition"><span>{state.stateCategory}</span><span>{valueTypes[state.valueType]}</span><small>{changes.length} 条变化事实</small></div>
    {changes.length?<ol className="arc-facts" aria-label="变化记录，从新到旧">
      {changes.slice().sort((a,b)=>b.createdAt-a.createdAt).map(c=><li key={c.id} tabIndex={-1} data-state-change-id={c.id} data-located={c.id===initialChangeId}><div className="arc-fact-head">
        <h4>{eventName(graph,c.eventId)}</h4><small>重要性 {c.importance}/5</small></div>
        <div className="arc-transition"><div><small>变化前</small><pre>{displayValue(c.beforeValue)}</pre></div>
          <Icon name="arrow" size={16}/><div><small>变化后</small><pre>{displayValue(c.afterValue)}</pre></div></div>
        {c.changeDescription && <p className="arc-prose">{c.changeDescription}</p>}
        {(c.effectiveEventTimeId || c.transferId) && <div className="arc-anchors">
          {c.effectiveEventTimeId && <span><Icon name="clock" size={13}/>{timeName(graph,c.effectiveEventTimeId)}</span>}
          {c.transferId && <span><Icon name="link" size={13}/>{transferName(graph,c.transferId)}</span>}</div>}
      </li>)}</ol>:<p className="arc-empty">这个状态还没有变化事实。</p>}
  </>
}
export function ArcProfile({arc}:{arc:CharacterArc}){
  return <div className="arc-profile"><div className="arc-direction">
    <div><small>起始状态</small><p>{arc.initialState || '未填写'}</p></div><Icon name="arrow" size={19}/>
    <div><small>最终状态</small><p>{arc.finalState || '未填写'}</p></div></div>
    <dl>{(['coreBelief','centralConflict','transformationDirection'] as const).map(key=>
      <div key={key}><dt>{arcFields.find(([k])=>k===key)![1]}</dt><dd>{arc[key] || '未填写'}</dd></div>)}</dl>
  </div>
}
const actionLabel={created:'建立',edited:'修改',removed:'移除'} as const
export function ArcHistory({entries,projectId}:{entries:ArcVersion[];projectId:string}){
  const [targetId,setTarget]=useState('')
  const [baseId,setBase]=useState<string|null>(null)
  const versions=entries.slice().sort((a,b)=>b.createdAt-a.createdAt || b.version-a.version)
  const target=versions.find(v=>v.id===targetId) ?? versions[0]
  const candidates=versions.filter(v=>v.id!==target?.id && v.arcId===target?.arcId && v.version<target.version)
  const base=candidates.find(v=>v.id===baseId) ?? (baseId===null?candidates[0]:undefined)
  const title=(v:ArcVersion)=>'v'+v.version+' · '+actionLabel[v.action]+' · '+v.arc.arcType
  if(!target)return <p className="arc-empty">此人物在当前作品还没有弧光历史。</p>
  const fields=arcFields.filter(([key])=>!base || target.arc[key]!==base.arc[key])
  return <section className="arc-history" aria-label="弧光版本对照"><div className="ev-field-pair">
    <label>查看版本<select aria-label="查看版本" value={target.id} onChange={e=>{setTarget(e.target.value);setBase(null)}}>
      {versions.map(v=><option key={v.id} value={v.id}>{title(v)}</option>)}</select></label>
    <label>对照版本<select aria-label="对照版本" value={base?.id ?? ''} onChange={e=>setBase(e.target.value)}>
      <option value="">单独查看</option>{candidates.map(v=><option key={v.id} value={v.id}>{title(v)}</option>)}</select></label></div>
    {fields.length?<dl>{fields.map(([key,label])=><div key={key}><dt>{label}</dt><dd className={base?'arc-compare':''}>
      {base && <p><small>v{base.version}</small><span>{base.arc[key] || '未填写'}</span></p>}
      <p><small>v{target.version}</small><span>{target.arc[key] || '未填写'}</span></p></dd></div>)}</dl>:
      <p className="arc-empty">{target.action==='removed'?'此版本记录了移除操作，字段与所选版本相同。':'两个版本的弧光字段相同。'}</p>}
    {target.reference&&<StoredArcReference key={target.id} projectId={projectId} characterId={target.arc.characterId} reference={target.reference}/>}
  </section>
}
