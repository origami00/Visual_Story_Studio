import { useEffect, useRef, useState } from 'react'
import { explain, native } from '../native'
import { Dialog } from '../UI'
import { editorText } from '../lineEndings'
import { VariantSession } from './session'
import { variantNative, type Catalog, type Create, type Primary, type Variant, type Version } from './native'
import type { MergeTarget } from '../advancedHistory/native'
import { openScreenplay } from '../screenplay/native'
import type { ScriptSnapshot } from '../screenplay/session'
import type { CreateNodeScreenplay, NodeScreenplay } from './native'
import {NodeScriptLifecycle} from './NodeScriptLifecycle'
import './variants.css'
import { VariantLineage } from './VariantLineage'
const historyLabels:Record<string,string>={initial:'初稿',manual:'保存',pre_restore:'恢复前',post_restore:'恢复后'}
const relationLabels:Record<string,string>={derived_from:'派生',copied_from:'复制',translated_from:'翻译',references:'引用',alternative_to:'平行版本'}
export function VariantStudio({projectId,workId,title,initial,closeRequest,onClose,preferredVariantId,onAdvanced,onScript,onScriptsChanged}:{
  onScriptsChanged?:()=>Promise<void>
  onScript?:(snapshot:ScriptSnapshot)=>Promise<void>
  projectId:string;workId:string;title:string;initial:Catalog;closeRequest:number;onClose:()=>void;preferredVariantId?:string;onAdvanced?:(target:MergeTarget)=>void|Promise<void>
}) {
  const [catalog,setCatalog]=useState(initial)
  const [lifecycle,setLifecycle]=useState(false)
  const [lineage,setLineage]=useState<number>()
  const first=initial.nodes.find(n=>n.variants.some(v=>v.id===preferredVariantId))??initial.nodes[0]
  const [nodeId,setNode]=useState(first?.id ?? '')
  const [session,setSession]=useState(()=>{const v=first?.variants.find(v=>v.id===preferredVariantId) ?? first?.variants.find(v=>v.isPrimary) ?? first?.variants[0];return v ? new VariantSession(v,variantNative,()=>crypto.randomUUID()) : undefined})
  const [text,setText]=useState(session?.current.text ?? '')
  const [copy,setCopy]=useState(false)
  const [busy,setBusy]=useState(false)
  const [error,setError]=useState('')
  const [versions,setVersions]=useState<Version[]>()
  const [preview,setPreview]=useState<Version>()
  const [form,setForm]=useState<{mode:Create['mode'];name:string;relation:Create['relationType']}|{mode:'screenplay';name:string;seedFromText:boolean}>()
  const [leave,setLeave]=useState<{run:()=>void|Promise<void>;discard:boolean}>()
  const pendingOperation=useRef<{fingerprint:string;command:string} | undefined>(undefined)
  const pendingMutation=useRef<(()=>Promise<void>) | undefined>(undefined)
  const composing=useRef(false)
  const operationActive=useRef(false)
  const lastClose=useRef(closeRequest)
  const touchedDraft=useRef(false)
  const [checkpoint,setCheckpoint]=useState('')
  const selected=catalog.nodes.find(n=>n.id===nodeId)
  const current=session?.current
  const dirty=!!session?.dirty(text) || copy
  function install(v:Variant|undefined) {
    pendingOperation.current=undefined;pendingMutation.current=undefined;touchedDraft.current=false;setCheckpoint('')
    setSession(v ? new VariantSession(v,variantNative,()=>crypto.randomUUID()) : undefined)
    setText(v?.text ?? '');setCopy(false);setVersions(undefined);setPreview(undefined);setError('')
  }
  function guard(continuation:()=>void|Promise<void>) {
    if (busy || operationActive.current || composing.current) {setError('请先完成输入或当前保存。');return}
    if (dirty || form || pendingOperation.current) {setLeave({run:continuation,discard:false});return}
    void run(async()=>{await session?.releaseDraft();await continuation()})
  }
  useEffect(()=>{
    if (lastClose.current!==closeRequest) {lastClose.current=closeRequest;if(!lifecycle&&lineage===undefined)guard(onClose)}
  },[closeRequest])
  useEffect(()=>{
    if(!session||busy||composing.current||(!session.dirty(text)&&!copy&&!touchedDraft.current))return
    let alive=true
    const timer=window.setTimeout(()=>{void session.checkpoint(text,copy).then(staged=>{
      if(alive&&staged){touchedDraft.current=true;setCheckpoint(session.dirty(text)||copy?'恢复草稿已暂存':'')}
    },()=>{if(alive)setCheckpoint('恢复草稿未能暂存，请保留输入并重试保存。')})},600)
    return()=>{alive=false;window.clearTimeout(timer)}
  },[session,text,copy,busy])
  async function run(action:()=>Promise<void>) {
    if (operationActive.current || composing.current) return
    operationActive.current=true
    setBusy(true);setError('')
    try {await action()} catch(reason) {
      if(session?.released)setSession(new VariantSession(session.current,variantNative,()=>crypto.randomUUID()))
      const code=reason instanceof Error?reason.message:String(reason)
      if (['REVISION_CONFLICT','COMMAND_INVALID','VARIANT_UNSUPPORTED','READ_ONLY','TARGET_NOT_FOUND','COMMAND_PERMISSION_DENIED','IDEMPOTENCY_KEY_REUSED','RECOVERY_PENDING','SCRIPT_LINK_INVALID','INVALID_SCRIPT','INVALID_TITLE'].includes(code)) pendingOperation.current=undefined
      if (!pendingOperation.current) pendingMutation.current=undefined
      setError(explain(reason))
    } finally {operationActive.current=false;setBusy(false)}
  }
  async function refresh(id=current?.id) {
    const next=await variantNative.list(projectId,workId);setCatalog(next)
    return next.nodes.flatMap(n=>n.variants).find(v=>v.id===id)
  }
  async function save() {
    if (!session || (!session.dirty(text) && !copy)) return
    const saved=await session.save(text,copy)
    setText(saved.text);setCopy(false);setVersions(undefined);setPreview(undefined)
    await refresh(saved.id)
  }
  function operationKey(payload:unknown) {
    const fingerprint=JSON.stringify(payload)
    if (pendingOperation.current && pendingOperation.current.fingerprint!==fingerprint) throw new Error('请先重试未确认的操作，再进行新的操作。')
    pendingOperation.current ??= {fingerprint,command:crypto.randomUUID()}
    return pendingOperation.current.command
  }
  async function activateScript(snapshot:ScriptSnapshot, expectedId?:string) {
    if (!onScript || snapshot.kind!=='screenplay' || snapshot.projectId!==projectId ||
        snapshot.workId!==workId || (expectedId && expectedId!==snapshot.documentId)) throw new Error('SCRIPT_LINK_INVALID')
    await onScript(snapshot)
  }
  async function openLinked(entry:NodeScreenplay) {
    const updated=await variantNative.list(projectId,workId)
    const exact=updated.nodes.find(n=>n.id===nodeId)?.screenplays?.some(s=>
      s.documentId===entry.documentId && s.variantId===entry.variantId && s.sourceVariantId===entry.sourceVariantId)
    if (!exact) throw new Error('SCRIPT_LINK_INVALID')
    await activateScript(await openScreenplay(projectId,entry.documentId),entry.documentId)
  }
  async function create() {
    if (!form || !selected) return
    if (form.mode==='screenplay') {
      if (!session || !current || !onScript || dirty || selected.id!==current.nodeId) return
      const data={projectId,workId,nodeId:selected.id,sourceVariantId:current.id,title:form.name,
        expectedNodeRevision:selected.revision,expectedSourceRevision:current.revision,
        expectedBlockRevision:current.blockRevision,seedFromText:form.seedFromText}
      const request:CreateNodeScreenplay={...data,commandId:operationKey(data)}
      pendingMutation.current=async()=>{
        await session.releaseDraft()
        await activateScript(await variantNative.createScreenplay(request))
        pendingOperation.current=undefined
        pendingMutation.current=undefined
      }
      await pendingMutation.current()
      return
    }
    const source=form.mode==='blank'?undefined:session?.current
    const request:Create={projectId,workId,nodeId:selected.id,expectedNodeRevision:selected.revision,
      name:form.name,mode:form.mode,sourceVariantId:source?.id ?? null,expectedSourceRevision:source?.revision ?? null,
      expectedSourceBlockRevision:source?.blockRevision ?? null,relationType:form.mode==='blank'?null:form.relation,commandId:''}
    request.commandId=operationKey({...request,commandId:undefined})
    pendingMutation.current=async()=>{
      const created=await variantNative.create(request)
      pendingOperation.current=undefined;pendingMutation.current=undefined;setForm(undefined);await refresh(created.id);install(created)
    }
    await pendingMutation.current()
  }
  async function primary() {
    if (!current || !selected) return
    const previous=selected.variants.find(v=>v.isPrimary)
    const request:Primary={projectId,workId,nodeId:current.nodeId,variantId:current.id,expectedRevision:current.revision,
      expectedNodeRevision:selected.revision,previousPrimaryId:previous?.id ?? null,
      expectedPreviousRevision:previous?.revision ?? null,commandId:''}
    request.commandId=operationKey({...request,commandId:undefined})
    pendingMutation.current=async()=>{
      const updated=await variantNative.primary(request)
      pendingOperation.current=undefined;pendingMutation.current=undefined;await refresh(updated.id);install(updated)
    }
    await pendingMutation.current()
  }
  if(lineage!==undefined&&current)return <VariantLineage openedAt={lineage} title={title} projectId={projectId} workId={workId} nodeId={current.nodeId} variantId={current.id} dirty={dirty} closeRequest={closeRequest} onClose={external=>{setLineage(undefined);if(external)guard(onClose)}}/>
  if(lifecycle)return <NodeScriptLifecycle projectId={projectId} workId={workId} title={title} closeRequest={closeRequest}
    onChanged={async()=>{const next=await variantNative.list(projectId,workId);setCatalog(next);await onScriptsChanged?.()}}
    onClose={async external=>{
      if(external){onClose();return}
      const next=await variantNative.list(projectId,workId);setCatalog(next)
      const node=next.nodes.find(n=>n.id===nodeId)??next.nodes[0];setNode(node?.id??'')
      const restored=node?.variants.find(v=>v.id===current?.id)??node?.variants.find(v=>v.isPrimary)??node?.variants[0]
      install(restored);setLifecycle(false)
    }}/>
  return <section className="variant-studio" onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}} onKeyDown={e=>{
    if(e.ctrlKey && e.code==='KeyS'){e.preventDefault();if(!busy&&!composing.current)void run(save)}
    if(e.ctrlKey && e.code==='KeyW'){e.preventDefault();guard(onClose)}
  }}>
    <header className="variant-header"><strong>{title} · 正文变体</strong><span className="spacer"/>
      {onAdvanced&&<button disabled={busy||dirty||!!form||!!session?.pending||!current||current.reference} title={current?.reference?'引用稿请先明确复制后编辑并保存，再合并':undefined} onClick={()=>{if(!current)return;guard(()=>onAdvanced({kind:'variant',workId,nodeId:current.nodeId,variantId:current.id,expectedRevision:current.revision,expectedBlockRevision:current.blockRevision,copyOnWrite:false}))}}>高级版本</button>}
      <button disabled={busy} onClick={()=>guard(onClose)}>返回作品</button></header>
    <div className="variant-content">
      <aside>
        <label>故事节点<select aria-label="故事节点" value={nodeId} disabled={busy} onChange={e=>{
          const id=e.target.value;guard(async()=>{const next=await variantNative.list(projectId,workId);setCatalog(next);setNode(id);const node=next.nodes.find(n=>n.id===id);install(node?.variants.find(v=>v.isPrimary) ?? node?.variants[0]);setForm(undefined)})
        }}>{catalog.nodes.map(n=><option key={n.id} value={n.id}>{n.title}</option>)}</select></label>
        {!catalog.nodes.length && <p>当前作品没有可写正文的故事节点。请先在故事结构中建立节点。</p>}
        <div className="variant-list">{selected?.variants.map(v=><button key={v.id} aria-pressed={current?.id===v.id} disabled={busy}
          onClick={()=>guard(async()=>install(await refresh(v.id)))}>{v.name}{v.isPrimary?' · 主正文':''}{v.reference?' · 引用':''}</button>)}</div>
        <button disabled={!selected || busy || dirty || !!form} onClick={()=>setForm({mode:'blank',name:'新变体',relation:null})}>新建变体</button>
        <button disabled={!current || busy || dirty || !!form} onClick={()=>setForm({mode:'copy',name:Array.from(current!.name).slice(0,90).join('')+' · 派生',relation:'derived_from'})}>复制为派生稿</button>
        <button disabled={!current || busy || dirty || !!form} onClick={()=>setForm({mode:'reference',name:Array.from(current!.name).slice(0,90).join('')+' · 引用',relation:'references'})}>新建引用稿</button>
        {onScript && <section className="variant-scripts" aria-label="同一节点的剧本">
          <strong>节点剧本</strong>
          <button disabled={busy||!!form||!!pendingOperation.current} onClick={()=>guard(()=>setLifecycle(true))}>节点剧本管理</button>
          {selected?.screenplays?.map(entry=><button key={entry.documentId} disabled={busy||!!form||!!pendingOperation.current}
            onClick={()=>guard(()=>openLinked(entry))} title={'打开剧本 · 修订 '+entry.revision}>{entry.title}</button>)}
          <button disabled={!current||busy||dirty||!!form||!!pendingOperation.current}
            onClick={()=>setForm({mode:'screenplay',name:Array.from(current!.name).slice(0,80).join('')+' · 剧本',seedFromText:false})}>
            新建剧本版
          </button>
        </section>}
        {form && <form onSubmit={e=>{e.preventDefault();void run(create)}}>
          <label>{form.mode==='screenplay'?'剧本名称':'变体名称'}<input value={form.name} maxLength={100} disabled={busy || !!pendingOperation.current} onChange={e=>setForm({...form,name:e.target.value})}/></label>
          {form.mode==='screenplay' && <>
            <label className="script-source"><input type="checkbox" checked={form.seedFromText} disabled={busy||!!pendingOperation.current}
              onChange={e=>setForm({...form,seedFromText:e.currentTarget.checked})}/>复制已保存的正文作为动作段落</label>
            <small>{form.seedFromText?'复制后可独立改编，后续互不覆盖。':'从空白剧本开始，保留与小说的关联。'}</small>
          </>}
          {form.mode==='copy' && <label>派生关系<select value={form.relation ?? 'derived_from'} disabled={busy || !!pendingOperation.current} onChange={e=>setForm({...form,relation:e.target.value as Create['relationType']})}>
            <option value="derived_from">派生</option><option value="copied_from">复制</option><option value="translated_from">翻译</option>
          </select></label>}
          <button disabled={busy || !form.name.trim()}>{form.mode==='screenplay'?'创建并打开剧本':'创建'}</button><button type="button" disabled={busy || !!pendingOperation.current} onClick={()=>setForm(undefined)}>取消</button>
        </form>}
      </aside>
      <main>
        {current ? <>
          <div className="variant-toolbar"><strong key={current.id} data-entity-kind="contentVariant"
            data-entity-id={current.id} data-search-field="title">{current.name}</strong><span>修订 {current.revision}</span>
            <button disabled={busy || !dirty} onClick={()=>void run(save)}>保存正文</button>
            <button disabled={busy || dirty || current.isPrimary || !!form} onClick={()=>void run(primary)}>设为主正文</button>
            <button disabled={busy||!!form||!!session?.pending||!!pendingOperation.current} onClick={()=>{if(composing.current||operationActive.current){setError('请先完成输入或当前保存。');return}setError('');setLineage(closeRequest)}}>派生谱系与对照</button>
            <button disabled={busy || dirty} onClick={()=>void run(async()=>setVersions(await variantNative.history(projectId,workId,current.id)))}>正文历史</button>
            <button disabled={busy} onClick={()=>void run(async()=>{await native.export(current.name,text)})}>另存副本</button>
          </div>
          {current.reference && !copy && <p className="variant-reference">此稿引用另一份正文，当前只读。
            <button disabled={busy||!!form||!!pendingOperation.current} onClick={()=>setCopy(true)}>复制后编辑</button></p>}
          <textarea key={current.id} data-entity-kind="contentVariant" data-entity-id={current.id}
            data-block-id={current.blockId} data-block-revision={current.blockRevision} data-search-field="text"
            aria-label="变体正文" value={editorText(text)} readOnly={busy || !!form || !!pendingOperation.current || (current.reference&&!copy)} spellCheck={false}
            onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}
            onChange={e=>{const value=e.currentTarget.value;setText(before=>session!.edit(before,value))}}/>
          {versions && <div className="variant-history"><h3>正文历史</h3>{versions.map(v=><button key={v.id} disabled={busy} onClick={()=>setPreview(v)}>第 {v.number} 次记录 · {historyLabels[v.kind] ?? '历史记录'}</button>)}
            {preview && <div><pre>{preview.snapshot.text || '（空白正文）'}</pre><p>恢复将保留当前稿件和后续历史，并追加一条正文恢复记录。</p>
              <button disabled={busy || dirty || !!form || !!pendingOperation.current || (current.reference&&!copy)} onClick={()=>{
                const version=preview;setText(version.snapshot.text);void run(async()=>{const restored=await session!.save(version.snapshot.text,copy,version.id);setText(restored.text);setCopy(false);setVersions(undefined);setPreview(undefined);await refresh(restored.id)})
              }}>恢复此版本正文</button></div>}
          </div>}
          <div className="variant-lineage">{catalog.relations.filter(r=>r.targetVariantId===current.id||r.sourceVariantId===current.id).map((r,i)=>{
            const all=catalog.nodes.flatMap(n=>n.variants);return <p key={i}>{all.find(v=>v.id===r.sourceVariantId)?.name ?? '已保留来源'} → {relationLabels[r.relationType] ?? r.relationType} → {all.find(v=>v.id===r.targetVariantId)?.name ?? selected?.screenplays?.find(s=>s.variantId===r.targetVariantId)?.title ?? '已保留变体'}</p>
          })}</div>
        </> : <p>选择一份正文变体，或为当前节点新建变体。</p>}
      </main>
    </div>
    {error && <p className="variant-error" role="alert">{error}{pendingMutation.current && <button disabled={busy} onClick={()=>void run(pendingMutation.current!)}>重试未确认操作</button>}</p>}
    <footer><span>{busy?'正在处理…':session?.pending?'保存结果尚待确认':dirty?'有未保存改动':'已保存'}</span><span>{checkpoint}</span></footer>
    {leave && <Dialog title="保留未保存变体" busy={busy} close={()=>setLeave(undefined)}>
      <p>{leave.discard?'确认放弃窗口中的未保存输入？未决写入可能已提交，重开时仍以磁盘记录为准。':'正文或新建名称还没有保存。请先保存、取消本次操作，或明确放弃。'}</p>
      <button disabled={busy} onClick={()=>setLeave(undefined)}>继续编辑</button>
      {leave.discard ? <button disabled={busy || composing.current} onClick={()=>{const action=leave.run;void run(async()=>{await session?.releaseDraft();setLeave(undefined);setForm(undefined);await action()})}}>确认放弃并继续</button> : <>
        <button disabled={busy || !!form || !!pendingOperation.current} onClick={()=>void run(async()=>{await save();await session?.releaseDraft();const action=leave.run;setLeave(undefined);await action()})}>保存并继续</button>
        <button disabled={busy} onClick={()=>setLeave({...leave,discard:true})}>放弃修改…</button>
      </>}
    </Dialog>}
  </section>
}
