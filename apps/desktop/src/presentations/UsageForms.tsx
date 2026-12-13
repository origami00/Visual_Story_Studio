import { useRef, useState, type ReactNode } from 'react'
import { StructureForm } from '../structure/StructureForm'
import { explain } from '../native'
import { incidentFields,incidentLabels,presentationFields,storyUsage,type UsageAction,type UsageCatalog,type UsageRequest,type Presentation,type CastLink,type Incident } from './types'
export type Editor = {kind:'presentation';row?:Presentation} | {kind:'cast';row?:CastLink} | {kind:'incident';row?:Incident} | {kind:'lifecycle';action:UsageAction;title:string}
interface Props {catalog:UsageCatalog;projectId:string;documentId:string;eventId?:string;nodeId?:string;editor:Editor;close:()=>void;saved:(catalog:UsageCatalog)=>void}
/** Pin the source catalog and command ID for retries; refreshing never discards input. */
function CommitForm({title,action,children,...p}:Props & {title:string;action:()=>UsageAction;children:ReactNode}) {
 const [base,setBase]=useState(p.catalog);const [uncertain,setUncertain]=useState(false);const [reading,setReading]=useState(false);const [notice,setNotice]=useState('');const [compared,setCompared]=useState(false);
 const previous=useRef<UsageRequest|undefined>(undefined)
 async function submit(){
  const input=action();let next=input;let request=previous.current
  if(compared){
   if(input.kind==='saveIncident')next={...input,expectedRevision:base.incidentProfiles.find(r=>r.eventId===input.eventId)?.revision??null}
   else if('id' in input){const rows=input.kind.includes('Presentation')?base.presentations:base.sceneCharacters;const found=rows.find(r=>r.id===input.id);if(!found)throw new Error('最新目录中已找不到此记录。输入仍保留，请核对项目。');next={...input,revision:found.revision}}
   else if('eventId' in input){const found=base.incidentProfiles.find(r=>r.eventId===input.eventId);if(!found)throw new Error('最新目录中已找不到此档案。');next={...input,revision:found.revision}}
  }
  if(!uncertain&&(request?.expectedSnapshot!==base.snapshot||JSON.stringify(request.action)!==JSON.stringify(next))) request={projectId:p.projectId,documentId:p.documentId,expectedSnapshot:base.snapshot,commandId:crypto.randomUUID(),action:next}
  if(!request) throw new Error('请核对输入后重试。');previous.current=request
  try {const result=await storyUsage.commit(request);setUncertain(false);p.saved(result.catalog)}
  catch(e){const code=e instanceof Error?e.message:String(e);const known=['REVISION_CONFLICT','COMMAND_INVALID','TARGET_NOT_FOUND','IDEMPOTENCY_KEY_REUSED','PROJECT_BUSY','COMMAND_PERMISSION_DENIED','MIGRATION_SQL_FAILED','HISTORY_INVALID'].includes(code)||code.includes('请先')||code.includes('已有')
   setUncertain(!known);throw new Error(code==='REVISION_CONFLICT'?'叙事关联已变化。输入仍在这里。请读取最新关联并对照，再保存保留的输入。':known?explain(e):'保存结果尚未确认。请点再次核对保存，系统会重用原保存标识。')}
 }
 let latest:ReactNode
 if(compared){const edit=p.editor
  if(edit.kind==='presentation'&&edit.row){const row=base.presentations.find(r=>r.id===edit.row!.id);latest=row?<><p>最新呈现：{row.presentationType} · 顺序 {row.revealOrder}{row.archived?' · 已终止':''}</p><p>{row.description||'（无说明）'}</p></>:<p>记录已不可用</p>}
  else if(edit.kind==='incident'){const row=base.incidentProfiles.find(r=>r.eventId===p.eventId);latest=row?<><p>最新主角：{base.characters.find(c=>c.id===row.protagonistId)?.name}</p>{Object.entries(incidentLabels).map(([key,label])=><p key={key}>{label}：{row[key as keyof typeof incidentLabels]||'—'}</p>)}</>:<p>尚无档案</p>}
  else if(edit.kind==='cast'&&edit.row){const row=base.sceneCharacters.find(r=>r.id===edit.row!.id);latest=<p>{row?.description??'记录已不可用'}</p>}
 }
 return <StructureForm title={title} submit={uncertain?'再次核对保存':'保存到项目'} forceProtect={uncertain} onDismiss={p.close} onSubmit={submit}>
  <fieldset disabled={uncertain||reading} className="su-fields">{children}</fieldset>
  <p role="status">{notice}</p>{compared&&<details open className="su-comparison"><summary>最新记录，供保存前对照</summary>{latest??<p>已核对最新关联版本，保存时仍会验证依赖。</p>}</details>}
  <button type="button" disabled={uncertain||reading} onClick={async()=>{setReading(true);try{setBase(await storyUsage.read(p.projectId,p.documentId));setCompared(true);setNotice('已读取最新关联。请对照最新记录与保留的输入，再保存。')}catch(e){setNotice(explain(e))}finally{setReading(false)}}}>读取最新关联</button>
 </StructureForm>
}
export function UsageForm(p:Props){
 if(p.editor.kind==='presentation')return <PresentationForm {...p} row={p.editor.row}/>
 if(p.editor.kind==='cast')return <CastForm {...p} row={p.editor.row}/>
 if(p.editor.kind==='incident')return <IncidentForm {...p} row={p.editor.row}/>
 const {action,title}=p.editor
 return <CommitForm {...p} title={title} action={()=>action}><p>{title}后保留原记录与历史。恢复时将重新核对作品使用、节点和人物身份。</p></CommitForm>
}
function PresentationForm(p:Props&{row?:Presentation}){
 const [fields,setFields]=useState(()=>presentationFields(p.row));
 const links=p.catalog.eventWorkLinks.filter(l=>l.active&&(!p.eventId||l.eventId===p.eventId)&&(!p.nodeId||l.workId===p.catalog.nodes.find(n=>n.id===p.nodeId)?.workId)&&p.catalog.works.some(w=>w.id===l.workId&&!w.archived)&&p.catalog.events.some(e=>e.id===l.eventId&&!e.archived))
 const [linkId,setLink]=useState(p.row?.eventWorkLinkId??links[0]?.id??'');const link=p.catalog.eventWorkLinks.find(l=>l.id===linkId)
 const nodes=p.catalog.nodes.filter(n=>!n.archived&&n.workId===link?.workId)
 const [nodeId,setNode]=useState(p.row?.nodeId??p.nodeId??nodes[0]?.id??'')
 const bindingNode=nodes.find(n=>n.id===nodeId)
 return <CommitForm {...p} title={p.row?'编辑事件呈现':'新增事件呈现'} action={()=>{
  if(!p.row&&(!link||!bindingNode))throw new Error('请选择同一作品的事件使用和场景节点。')
  if(!fields.presentationType.trim()||!Number.isSafeInteger(fields.revealOrder)||fields.revealOrder<0)throw new Error('请填写呈现方式和有效的揭示顺序。')
  return p.row?{kind:'editPresentation',id:p.row.id,revision:p.row.revision,fields}:{kind:'createPresentation',eventWorkLinkId:linkId,nodeId,fields}
 }}>
  {p.row?<p>绑定：{p.catalog.works.find(w=>w.id===p.row!.workId)?.name} · {p.catalog.nodes.find(n=>n.id===p.row!.nodeId)?.name}<br/>原事件：{p.catalog.events.find(e=>e.id===p.row!.eventId)?.name}</p>:<>
  <label>事件的作品使用<select aria-label="事件的作品使用" value={linkId} onChange={e=>{setLink(e.target.value);const next=p.catalog.eventWorkLinks.find(l=>l.id===e.target.value);setNode(p.nodeId??p.catalog.nodes.find(n=>n.workId===next?.workId&&!n.archived)?.id??'')}}><option value="">选择事件使用</option>{links.map(l=><option key={l.id} value={l.id}>{p.catalog.works.find(w=>w.id===l.workId)?.name} · {p.catalog.events.find(e=>e.id===l.eventId)?.name}</option>)}</select></label>
  <label>场景节点<select aria-label="场景节点" value={nodeId} disabled={!!p.nodeId} onChange={e=>setNode(e.target.value)}><option value="">选择节点</option>{nodes.map(n=><option key={n.id} value={n.id}>{n.name} · {n.id.slice(-6)}</option>)}</select></label></>}
  <label>呈现方式<input required maxLength={64} value={fields.presentationType} onChange={e=>setFields({...fields,presentationType:e.target.value})}/></label>
  <label>视角人物<select aria-label="视角人物" value={fields.viewpointCharacterId??''} onChange={e=>setFields({...fields,viewpointCharacterId:e.target.value||null})}><option value="">未指定视角</option>{p.catalog.characters.filter(c=>!c.archived).map(c=><option key={c.id} value={c.id}>{c.name} · {c.id.slice(-6)}</option>)}</select></label>
  <label>揭示顺序<input type="number" min={0} step={1} value={fields.revealOrder} onChange={e=>setFields({...fields,revealOrder:Number(e.target.value)})}/></label>
  <label><input type="checkbox" checked={fields.isPrimary} onChange={e=>setFields({...fields,isPrimary:e.target.checked})}/>主要呈现</label>
  <label>呈现说明<textarea maxLength={20000} value={fields.description} onChange={e=>setFields({...fields,description:e.target.value})}/></label>
 </CommitForm>
}
function CastForm(p:Props&{row?:CastLink}){
 const node=p.catalog.nodes.find(n=>n.id===p.nodeId);const links=p.catalog.characterWorkLinks.filter(l=>l.active&&l.workId===node?.workId&&p.catalog.characters.some(c=>c.id===l.characterId&&!c.archived)&&!p.catalog.sceneCharacters.some(c=>!c.archived&&c.nodeId===p.nodeId&&c.characterId===l.characterId))
 const [linkId,setLink]=useState(links[0]?.id??'');const [description,setDescription]=useState(p.row?.description??'')
 return <CommitForm {...p} title={p.row?'编辑场景人物':'关联场景人物'} action={()=>{
  if(!p.row&&(!p.nodeId||!links.some(l=>l.id===linkId)))throw new Error('请选择本作品有效的人物使用。')
  return p.row?{kind:'editCharacterLink',id:p.row.id,revision:p.row.revision,description}:{kind:'addCharacter',characterWorkLinkId:linkId,nodeId:p.nodeId!,description}
 }}>
  {p.row?<p>{p.catalog.characters.find(c=>c.id===p.row!.characterId)?.name} · {node?.name}</p>:<label>本作品人物<select aria-label="本作品人物" value={linkId} onChange={e=>setLink(e.target.value)}><option value="">选择人物使用</option>{links.map(l=><option key={l.id} value={l.id}>{l.name} · {l.characterId.slice(-6)}</option>)}</select></label>}
  {!p.row&&!links.length&&<p>请先在人物目录为本作品关联人物。</p>}
  <label>场景人物说明<textarea maxLength={20000} value={description} onChange={e=>setDescription(e.target.value)}/></label>
 </CommitForm>
}
function IncidentForm(p:Props&{row?:Incident}){
 const [fields,setFields]=useState(()=>incidentFields(p.row))
 return <CommitForm {...p} title="激励事件档案" action={()=>{if(!fields.protagonistId)throw new Error('请选择项目内的主角。');return {kind:'saveIncident',eventId:p.eventId!,expectedRevision:p.row?.revision??null,fields}}}>
  <label>主角<select aria-label="主角" value={fields.protagonistId} onChange={e=>setFields({...fields,protagonistId:e.target.value})}><option value="">选择主角</option>{p.catalog.characters.filter(c=>!c.archived).map(c=><option key={c.id} value={c.id}>{c.name} · {c.id.slice(-6)}</option>)}</select></label>
  {Object.entries(incidentLabels).map(([key,label])=><label key={key}>{label}<textarea maxLength={20000} value={fields[key as keyof typeof incidentLabels]} onChange={e=>setFields({...fields,[key]:e.target.value})}/></label>)}
 </CommitForm>
}
