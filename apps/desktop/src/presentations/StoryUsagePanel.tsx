import { useEffect,useLayoutEffect,useRef,useState } from 'react'
import { explain } from '../native'
import { UsageForm,type Editor } from './UsageForms'
import { incidentLabels,storyUsage,type UsageCatalog } from './types'
import '../structure/structure.css'
import './usage.css'
interface Props {initialRecordId?:string;initialRecordKind?:'eventPresentation'|'sceneCharacter'|'incitingIncident';projectId:string;documentId:string;eventId?:string;nodeId?:string;refreshKey?:string|number;catalog?:UsageCatalog;disabled?:boolean;onCatalog?:(catalog:UsageCatalog)=>void;onProtectedChange?:(dirty:boolean)=>void}
export function StoryUsagePanel(props:Props){return <Panel key={JSON.stringify([props.projectId,props.documentId,props.eventId,props.nodeId])} {...props}/>}
function Panel(p:Props){
 const [own,setOwn]=useState<UsageCatalog>();const [error,setError]=useState('');const [loading,setLoading]=useState(false);const [attempt,setAttempt]=useState(0);const [editor,setEditor]=useState<Editor>();const [notice,setNotice]=useState('')
 const catalog=p.catalog??own
 const panel=useRef<HTMLElement>(null);const located=useRef('');const [targetMissing,setTargetMissing]=useState(false)
 useEffect(()=>{const targetKey=(p.initialRecordKind??'')+':'+(p.initialRecordId??'');if(!catalog||!p.initialRecordId||located.current===targetKey)return;const suffix=p.initialRecordKind?'[data-story-usage-kind="'+p.initialRecordKind+'"]':'';const el=panel.current?.querySelector<HTMLElement>('[data-story-usage-id="'+CSS.escape(p.initialRecordId)+'"]'+suffix);setTargetMissing(!el);if(el){located.current=targetKey;el.scrollIntoView({block:'center'});el.focus({preventScroll:true})}},[catalog,p.initialRecordId,p.initialRecordKind])
 useEffect(()=>{if(p.catalog)return;let current=true;setLoading(true);setError('');void storyUsage.read(p.projectId,p.documentId).then(v=>{if(current)setOwn(v)}).catch(e=>{if(current)setError(explain(e))}).finally(()=>{if(current)setLoading(false)});return()=>{current=false}},[p.projectId,p.documentId,p.catalog,p.refreshKey,attempt])
 useLayoutEffect(()=>{p.onProtectedChange?.(!!editor);return()=>p.onProtectedChange?.(false)},[!!editor,p.onProtectedChange])
 useEffect(()=>{if(!editor)return;const guard=(e:BeforeUnloadEvent)=>{e.preventDefault();e.returnValue=''};window.addEventListener('beforeunload',guard);return()=>window.removeEventListener('beforeunload',guard)},[editor])
 if(loading&&!catalog)return <p role="status">正在读取正式叙事关联…</p>
 if(error)return <div role="alert">{error}<button type="button" onClick={()=>setAttempt(n=>n+1)}>重新读取叙事关联</button></div>
 if(!catalog)return null
 if(!catalog.available)return <p className="su-hint">此项目尚未启用正式叙事呈现格式。</p>
 const node=catalog.nodes.find(n=>n.id===p.nodeId);const work=catalog.works.find(w=>w.id===node?.workId)
 const presentations=catalog.presentations.filter(r=>(!p.eventId||r.eventId===p.eventId)&&(!p.nodeId||r.nodeId===p.nodeId));const cast=catalog.sceneCharacters.filter(r=>r.nodeId===p.nodeId)
 const incident=catalog.incidentProfiles.find(r=>r.eventId===p.eventId);const disabled=!!p.disabled||!!editor||loading
 const name=(id:string,items:{id:string;name:string}[])=>items.find(i=>i.id===id)?.name??'已不可用'
 return <section ref={panel} className="su-panel" aria-label={p.nodeId?'场景正式关联':'事件呈现与激励事件'}>
  {targetMissing&&<p role="alert">关联记录已不可用，请核对当前正式关联。</p>}
  <header><h3>事件呈现 <small>{presentations.filter(r=>!r.archived).length}</small></h3><button type="button" disabled={disabled||!!node?.archived||!!work?.archived} onClick={()=>setEditor({kind:'presentation'})}>新增呈现</button></header>
  <p className="su-hint">同一事件可在一个节点多次呈现。每次呈现独立保留。</p>
  {presentations.length?<ul>{presentations.map(r=><li key={r.id} tabIndex={-1} data-story-usage-id={r.id} data-story-usage-kind="eventPresentation" data-located={p.initialRecordId===r.id&&(!p.initialRecordKind||p.initialRecordKind==='eventPresentation')} data-archived={r.archived}>
   <strong>{p.eventId?name(r.nodeId,catalog.nodes):name(r.eventId,catalog.events)} · {r.presentationType}{r.archived?'（已终止）':''}</strong>
   <small>{name(r.workId,catalog.works)} · 顺序 {r.revealOrder}{r.isPrimary?' · 主要呈现':''}{r.viewpointCharacterId?' · 视角 '+name(r.viewpointCharacterId,catalog.characters):''}</small>
   {r.description&&<p>{r.description}</p>}
   <div>{!r.archived&&<button type="button" disabled={disabled||catalog.nodes.find(n=>n.id===r.nodeId)?.archived} onClick={()=>setEditor({kind:'presentation',row:r})}>编辑呈现</button>}
   <button type="button" disabled={disabled} onClick={()=>setEditor({kind:'lifecycle',title:r.archived?'恢复事件呈现':'终止事件呈现',action:{kind:r.archived?'restorePresentation':'archivePresentation',id:r.id,revision:r.revision}})}>{r.archived?'恢复呈现':'终止呈现'}</button><small>记录 {r.id.slice(-8)}</small></div>
  </li>)}</ul>:<p className="su-hint">尚无呈现记录。请先为事件关联作品。</p>}
  {p.nodeId&&<><header><h3>场景人物</h3><button type="button" disabled={disabled||node?.archived||work?.archived} onClick={()=>setEditor({kind:'cast'})}>关联人物</button></header>
  <ul>{cast.map(r=><li key={r.id} tabIndex={-1} data-story-usage-id={r.id} data-story-usage-kind="sceneCharacter" data-located={p.initialRecordId===r.id&&(!p.initialRecordKind||p.initialRecordKind==='sceneCharacter')} data-archived={r.archived}><strong>{name(r.characterId,catalog.characters)}{r.archived?'（已终止）':''}</strong><p>{r.description}</p><div>
   {!r.archived&&<button type="button" disabled={disabled||node?.archived} onClick={()=>setEditor({kind:'cast',row:r})}>编辑人物关联</button>}
   <button type="button" disabled={disabled} onClick={()=>setEditor({kind:'lifecycle',title:r.archived?'恢复场景人物':'终止场景人物关联',action:{kind:r.archived?'restoreCharacterLink':'archiveCharacterLink',id:r.id,revision:r.revision}})}>{r.archived?'恢复人物关联':'终止人物关联'}</button></div></li>)}</ul></>}
  {p.eventId&&<><header><h3>激励事件档案</h3>{!incident?.archived&&<button type="button" disabled={disabled} onClick={()=>setEditor({kind:'incident',row:incident})}>{incident?'编辑激励事件':'建立激励事件档案'}</button>}</header>
   {incident?<div tabIndex={-1} data-story-usage-id={incident.eventId} data-story-usage-kind="incitingIncident" data-located={p.initialRecordId===incident.eventId&&(!p.initialRecordKind||p.initialRecordKind==='incitingIncident')}><p>主角：{name(incident.protagonistId,catalog.characters)}{incident.archived?'（档案已归档）':''}</p><dl>{Object.entries(incidentLabels).map(([k,label])=><div key={k}><dt>{label}</dt><dd>{incident[k as keyof typeof incidentLabels]||'—'}</dd></div>)}</dl>
   <button type="button" disabled={disabled} onClick={()=>setEditor({kind:'lifecycle',title:incident.archived?'恢复激励事件档案':'归档激励事件档案',action:{kind:incident.archived?'restoreIncident':'archiveIncident',eventId:incident.eventId,revision:incident.revision}})}>{incident.archived?'恢复档案':'归档档案'}</button></div>:<p className="su-hint">记录这件事如何打破主角的初始平衡。</p>}</>}
  <p role="status">{notice}</p>
  {editor&&<UsageForm {...p} catalog={catalog} editor={editor} close={()=>setEditor(undefined)} saved={v=>{setOwn(v);p.onCatalog?.(v);setNotice('已保存正式叙事关联。')}}/>}
 </section>
}
