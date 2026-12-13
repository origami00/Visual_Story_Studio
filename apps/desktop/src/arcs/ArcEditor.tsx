import { useLayoutEffect, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { ArcReferencePanel, retainedFields, type ImportedFields } from './ArcReferencePanel'
import { ArcFields } from './ArcFields'
import { arcFields, changeValues, current, defaultInput, describe, editNames } from './model'
import { mutateArcGraph, readArcGraph, type ArcAction, type ArcEdit, type ArcGraph, type ArcRequest, type ArcWorkspaceProps } from './types'

interface Props extends Omit<ArcWorkspaceProps,'onClose'> {
  initial:ArcEdit
  graph:ArcGraph
  dismiss:()=>void
  saved:(graph:ArcGraph,action:ArcAction)=>void
  refresh:(graph:ArcGraph)=>void
}
const errors: Record<string,string> = {
  HISTORY_INVALID:'版本记录未通过校验。请保留草稿并核对来源。',
  ARC_REFERENCE_CHANGED:'参照弧光、版本或字段已变化。草稿仍在此处，可撤销带入后重新核对来源。',
  ARC_SCOPE_INVALID:'所选人物、作品、事件时间或转移不匹配。请核对关联。',
  ARC_REFERENCED:'变化事实已引用这个状态。项目会保留原定义和值类型。',
  ARC_DUPLICATE:'项目中已有相同的状态定义或作品弧光。请编辑既有记录。',
  ARC_VALUE_TYPE:'变化值与状态类型不符，或数值超出精度上限。',
  COMMAND_INVALID:'记录未通过项目校验。请核对输入。',
  COMMAND_PERMISSION_DENIED:'当前项目拒绝写入。请检查目录权限。',
  TARGET_NOT_FOUND:'找不到关联记录，请核对项目。',
  IDEMPOTENCY_KEY_REUSED:'保存标识有冲突。请保留输入并核对项目。',
  MIGRATION_SQL_FAILED:'项目写入失败。请检查磁盘空间和目录权限。',
  PROJECT_BUSY:'项目正忙。请稍后重试。',
}
function validate(draft:ArcEdit) {
  const size=(s:string)=>Array.from(s).length
  if(draft.kind==='putState'){
    const s=draft.state
    if(!s.stateName.trim() || size(s.stateName)>150)return '状态名称须为 1 至 150 字。'
    if(!s.stateCategory.trim() || size(s.stateCategory)>100)return '状态类别须为 1 至 100 字。'
    if(size(s.description)>20000)return '状态说明最多 20000 字。'
  } else if(draft.kind==='putArc'){
    const a=draft.arc
    if(!a.arcType.trim() || size(a.arcType)>64)return '弧光类型须为 1 至 64 字。'
    if(arcFields.some(([key])=>size(a[key])>20000))return '每项弧光说明最多 20000 字。'
  } else {
    if(!draft.change.eventId)return '请选择关联事件。'
    if(size(draft.change.changeDescription)>20000)return '变化说明最多 20000 字。'
  }
  return ''
}
export function ArcEditor({initial,graph,projectId,documentId,workId,workTitle,dismiss,saved,refresh,onDirtyChange}:Props) {
  const dialog=useRef<HTMLDialogElement>(null)
  const revision=useRef(graph.revision)
  const last=useRef<ArcRequest|null>(null)
  const lock=useRef(false)
  const [draft,setDraft]=useState(initial)
  const [reference,setReference]=useState<ImportedFields|null>(null)
  const kind=initial.kind==='appendChange'?graph.states.find(s=>s.id===initial.change.stateId)?.valueType ?? 'string':'string'
  const startValues=useRef([defaultInput(kind,true),defaultInput(kind,false)])
  const [before,setBefore]=useState(startValues.current[0])
  const [after,setAfter]=useState(startValues.current[1])
  const [busy,setBusy]=useState(false)
  const [outcome,setOutcome]=useState<'editing'|'conflict'|'unknown'>('editing')
  const [remote,setRemote]=useState<ArcGraph|null>(null)
  const [error,setError]=useState('')
  const [confirm,ask]=useState<'discard'|'remove'|null>(null)
  const dirty=JSON.stringify(draft)!==JSON.stringify(initial) || JSON.stringify([before,after])!==JSON.stringify(startValues.current)
  const guard=dirty || busy || outcome!=='editing'
  const callback=useRef(onDirtyChange)
  callback.current=onDirtyChange
  const existing=!!current(initial,graph)
  const noun=editNames[initial.kind]
  const title=(draft.kind==='appendChange'?'记录':existing?'编辑':'添加')+noun
  useLayoutEffect(()=>{
    const modal=dialog.current!
    modal.showModal()
    return ()=>{modal.close();callback.current?.(false)}
  },[])
  useLayoutEffect(()=>{
    callback.current?.(guard)
    if(!guard)return
    const unload=(e:BeforeUnloadEvent)=>{e.preventDefault();e.returnValue=''}
    window.addEventListener('beforeunload',unload)
    return ()=>window.removeEventListener('beforeunload',unload)
  },[guard])
  function close(){
    if(lock.current)return
    if(confirm)ask(null)
    else if(guard)ask('discard')
    else dismiss()
  }
  async function save(explicit?:ArcAction) {
    if(lock.current)return
    let action=explicit
    if(!action){
      const message=validate(draft)
      if(message){setError(message);return}
      if(draft.kind==='appendChange'){
        const state=graph.states.find(s=>s.id===draft.change.stateId)
        if(!state){setError(errors.TARGET_NOT_FOUND);return}
        try {action={kind:'appendChange',change:changeValues(draft.change,state,before,after)}}
        catch(e){setError(e instanceof Error?e.message:'请核对变化值。');return}
      }else if(draft.kind==='putArc'&&reference){
        const fields=retainedFields(reference,draft.arc)
        action=fields.length?{...draft,reference:{...reference.reference,fields}}:draft
      }else action=draft
    }
    const previous=last.current
    const request=previous && previous.expectedRevision===revision.current && JSON.stringify(previous.action)===JSON.stringify(action)
      ? previous : {projectId,workId,documentId,expectedRevision:revision.current,commandId:crypto.randomUUID(),action}
    last.current=request;lock.current=true;callback.current?.(true);setBusy(true);setError('')
    try{saved(await mutateArcGraph(request),action)}
    catch(e){
      const code=e instanceof Error?e.message:String(e)
      if(code==='REVISION_CONFLICT'){
        setOutcome('conflict');setError('人物记录已被更新。请对照磁盘版本后继续。')
      }else if(Object.hasOwn(errors,code)){
        setOutcome('editing');setError(errors[code])
      }else{
        setOutcome('unknown');setError('暂时无法确认提交结果。重试将使用原保存标识。')
      }
    }finally{lock.current=false;setBusy(false)}
  }
  async function compare(){
    if(lock.current)return
    lock.current=true;setBusy(true)
    try{setRemote(await readArcGraph(projectId,workId));setError('')}
    catch{setError('无法读取磁盘版本。请保留输入后重试。')}
    finally{lock.current=false;setBusy(false)}
  }
  function adopt(){
    if(!remote)return
    revision.current=remote.revision;last.current=null;refresh(remote);setRemote(null);setOutcome('editing')
  }
  function removeRecord(){
    ask(null)
    if(initial.kind==='putState')void save({kind:'removeState',id:initial.state.id})
    if(initial.kind==='putArc')void save({kind:'removeArc',id:initial.arc.id})
  }
  const latest=remote && current(draft,remote)
  return <dialog className="ev-dialog arc-dialog" ref={dialog} aria-label={title}
    onCancel={e=>{e.preventDefault();e.stopPropagation();close()}} onKeyDown={e=>{
      e.stopPropagation()
      if((e.ctrlKey || e.metaKey) && e.key.toLowerCase()==='s'){
        e.preventDefault()
        if(!e.nativeEvent.isComposing && !busy && !confirm && outcome==='editing')void save()
      }
    }}>
    <div className="ev-dialog-head"><h2>{title}</h2>
      <button type="button" aria-label="关闭编辑" disabled={busy} onClick={close}><Icon name="close"/></button></div>
    {confirm?<div className="ev-confirm"><h3>{confirm==='discard'?'放弃当前编辑？':'移除'+noun+'？'}</h3>
      <p>{confirm==='discard'?(outcome==='unknown'?'提交结果尚待核对，关闭将丢弃本地输入。':'未保存的输入将丢失。'):
        initial.kind==='putArc'?'当前作品将移除这份分析，历史版本仍可查阅。':'项目会检查已有变化事实对该定义的引用。'}</p>
      <div className="ev-actions"><button type="button" autoFocus onClick={()=>ask(null)}>继续编辑</button>
        <button type="button" className="ev-danger" onClick={()=>confirm==='discard'?dismiss():removeRecord()}>{confirm==='discard'?'放弃更改':'确认移除'}</button></div></div>:
    <form onSubmit={e=>{e.preventDefault();if(outcome==='editing')void save()}}>
      <fieldset disabled={busy || outcome==='unknown'}><ArcFields draft={draft} set={setDraft} graph={graph}
        before={before} after={after} setBefore={setBefore} setAfter={setAfter}/>
        {draft.kind==='putArc'&&outcome==='editing'&&<ArcReferencePanel projectId={projectId} workId={workId} workTitle={workTitle} draft={draft.arc}
          applied={reference} apply={entry=>{
            if(lock.current)return
            setDraft(current=>{
              if(current.kind!=='putArc')return current
              const arc={...current.arc}
              for(const key of entry.reference.fields)arc[key]=entry.imported[key]
              return {kind:'putArc',arc}
            })
            setReference(entry)
          }} undo={()=>{
            if(!reference||lock.current)return
            const arc={...draft.arc}
            for(const key of retainedFields(reference,arc))arc[key]=reference.previous[key]
            setReference(null);setDraft({kind:'putArc',arc});setError('')
          }}/>}
      </fieldset>
      {error && <p className="ev-error" role="alert">{error}</p>}
      {remote && <div className="ev-comparison"><h3>磁盘版本 · {remote.revision}</h3>
        <pre>{latest?describe(latest,remote):'磁盘中没有这条记录。'}</pre>
        {draft.kind==='appendChange' && <p>此状态当前已有 {remote.changes.filter(c=>c.stateId===draft.change.stateId).length} 条变化记录。</p>}
        <p>采用此版本为基础后，可继续调整草稿并保存。</p></div>}
      <div className="ev-actions">{existing && draft.kind!=='appendChange' && outcome==='editing' &&
        <button type="button" className="ev-delete" disabled={busy} onClick={()=>ask('remove')}><Icon name="trash" size={14}/>移除{noun}</button>}
        <button type="button" disabled={busy} onClick={close}>取消</button>
        {outcome==='unknown'?<button key="retry" type="button" className="ev-primary" disabled={busy}
          onClick={()=>{if(last.current)void save(last.current.action)}}>核对并重试</button>:
          outcome==='conflict'?<button key="compare" type="button" className="ev-primary" disabled={busy}
            onClick={e=>{e.preventDefault();if(remote)adopt();else void compare()}}>{remote?'以此版本继续编辑':'对照磁盘版本'}</button>:
          <button key="save" type="submit" className="ev-primary" disabled={busy || (existing && !dirty)}>
            <Icon name="saved" size={14}/>{busy?'正在保存…':draft.kind==='appendChange'?'追加事实':'保存'+noun}</button>}</div>
    </form>}
  </dialog>
}
