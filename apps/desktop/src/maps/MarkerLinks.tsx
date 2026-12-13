import {useState} from 'react'
import type {StoryTarget} from '../assets/api'
import {targetNames} from '../assets/display'
import {StoryTargetPicker} from '../assets/StoryTargetPicker'
import type {MapEdit,Marker,MarkerLink,MarkerTarget} from './api'

const choices = ['storyNode','storyEvent','character'] as const
const roles:Record<MarkerTarget,string>={storyNode:'场景位置',storyEvent:'发生地点',character:'活动地点'}
const label=(link:MarkerLink)=>link.targetTitle??('目标不可用 · '+link.targetId.slice(-8))

interface Props{
  marker:Marker
  links:MarkerLink[]
  disabled:boolean
  link:()=>void
  unlink:(row:MarkerLink)=>void
}

export function MarkerLinks({marker,links,disabled,link,unlink}:Props){
  const rows=links.filter(row=>row.markerId===marker.id&&row.mapId===marker.mapId)
  return <section className="map-story-links" aria-label="标注的故事关联">
    <div className="map-side-title"><h2>故事关联 · {rows.length}</h2>
      {!marker.archived && <button type="button" disabled={disabled} onClick={link}>添加故事关联</button>}
    </div>
    {rows.length===0 && <p>可把这个地点关联到场景、事件或人物。</p>}
    {rows.map(row=><div className="map-linked-target" key={row.id}>
      <div>
        <strong>{label(row)}</strong>
        <small>{targetNames[row.targetType]} · {row.usageRole} · {row.targetId.slice(-8)}</small>
        {row.currentRevision!=null&&row.targetRevision!==row.currentRevision &&
          <small>关联时为修订 {row.targetRevision}，现为修订 {row.currentRevision}</small>}
      </div>
      {!marker.archived && <button type="button" disabled={disabled} aria-label={'解除地点关联 · '+label(row)}
        onClick={()=>unlink(row)}>解除</button>}
    </div>)}
  </section>
}

interface FormProps{
  projectId:string
  documentId:string
  marker:Marker
  old?:MarkerLink
  locked:boolean
  busy:boolean
  cancel:()=>void
  submit:(edit:MapEdit)=>void
}

export function MarkerLinkForm({projectId,documentId,marker,old,locked,busy,cancel,submit}:FormProps) {
  const [kind,setKind]=useState<MarkerTarget>('storyNode')
  const [target,select]=useState<StoryTarget>()
  const [role,describe]=useState(roles.storyNode)
  const usageRole=role.trim()
  const binding={markerId:marker.id,mapId:marker.mapId}
  return <section className="map-link-form" aria-label={old?'解除地点关联':'关联故事对象'}>
    <h2>{old?'解除地点关联':'关联故事对象'}</h2>
    {old?<p>从「{marker.name}」解除「{label(old)}」的{old.usageRole}关联。标注和原记录都会保留。</p>:<>
      <p>当前位置 · {marker.name}</p>
      <label>对象类型<select aria-label="地点关联类型" disabled={locked} value={kind} onChange={e=>{
        const next=e.target.value as MarkerTarget
        setKind(next)
        select(undefined)
        describe(roles[next])
      }}>{choices.map(type=><option key={type} value={type}>{targetNames[type]}</option>)}</select></label>
      <fieldset disabled={locked}>
        <StoryTargetPicker key={kind} projectId={projectId} documentId={documentId} kind={kind}
          targetId={target?.id??''} onSelect={select}/>
        <label>关联用途<input aria-label="地点关联用途" value={role} maxLength={100}
          onChange={e=>describe(e.currentTarget.value)}/></label>
      </fieldset>
    </>}
    <div className="map-form-actions">
      <button type="button" onClick={cancel} disabled={busy}>取消编辑</button>
      {old?<button type="button" disabled={locked} onClick={()=>submit({kind:'unlinkMarker',...binding,linkId:old.id})}>
        确认解除地点关联</button>:<button type="button" className="map-primary" disabled={locked||!target||!usageRole}
        onClick={()=>target&&submit({kind:'linkMarker',...binding,target:{
          targetType:kind,targetId:target.id,targetRevision:target.revision,usageRole,
        }})}>保存地点关联</button>}
    </div>
  </section>
}
