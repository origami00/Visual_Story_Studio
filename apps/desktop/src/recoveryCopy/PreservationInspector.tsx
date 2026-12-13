import { useEffect,useRef,useState } from 'react'
import { explain } from '../native'
import { recoveryCopyApi,validPage,imageSource,mediaErrors,validMediaPage,type MediaCatalog,type MediaEntry,type MediaImage,type Catalog,type Entry,type Overview,type Selection,type Source,type Sources,type State,type TextPage,type Unit,type Units,type Version,type Versions } from './api'
import { PreservedCompare } from './PreservedCompare'
import { PreservedMedia } from './PreservedMedia'
import { compareErrors,validComparison,type CheckpointNumbers,type ComparePair,type CompareReply,type PreservedComparison } from './compare'
import './inspector.css'
/** Independent route: no editing session or selected disk path is installed in the writer. */
type Props={projectId:string;closeRequest?:number;onClose:()=>void}
export function PreservationInspector(props:Props){return <InspectionPanel key={props.projectId} {...props}/>}
function InspectionPanel({projectId,closeRequest=0,onClose}:Props){
 const [sources,setSources]=useState<Sources>()
 const [source,setSource]=useState<Source>()
 const [overview,setOverview]=useState<Overview>()
 const [catalog,setCatalog]=useState<Catalog>()
 const [entry,setEntry]=useState<Entry>()
 const [versions,setVersions]=useState<Version[]>([])
 const [before,setBefore]=useState<number|null>(null)
 const [state,setState]=useState<State>()
 const [units,setUnits]=useState<Unit[]>([])
 const [afterUnit,setAfterUnit]=useState<string|null>(null)
 const [selection,setSelection]=useState<Selection>()
 const [page,setPage]=useState<TextPage>()
 const [starts,setStarts]=useState<number[]>([0])
 const [ack,setAck]=useState(false)
 const [comparison,setComparison]=useState<PreservedComparison>()
 const [mediaVisible,showMedia]=useState(false)
 const [media,setMedia]=useState<MediaCatalog>()
 const [mediaEntry,setMediaEntry]=useState<MediaEntry>()
 const [preview,setPreview]=useState<string>()
 const [busy,setBusy]=useState(false)
 const [error,setError]=useState('')
 const [message,setMessage]=useState('')
 const job=useRef<string|null>(null)
 async function task<T>(action:(id:string)=>Promise<T>){const id=crypto.randomUUID();job.current=id;try{return await action(id)}finally{if(job.current===id)job.current=null}}
 function cancel(){if(job.current)void recoveryCopyApi.cancel(job.current).catch(reason=>setError(explain(reason)))}
 const active=useRef(false),live=useRef(true),copyToken=useRef<string|null>(null),lastClose=useRef(closeRequest),queued=useRef(false)
 async function run(action:()=>Promise<void>){
  if(active.current)return
  active.current=true;setBusy(true);setError('');setMessage('')
  try{await action()}catch(reason){
   if(live.current){
    const code=reason instanceof Error?reason.message:String(reason)
    if(code==='RECOVERY_COPY_STALE'||code==='RECOVERY_COPY_INVALID')setComparison(undefined)
    if(code==='RECOVERY_MEDIA_MISSING'||code==='RECOVERY_MEDIA_MISMATCH'||(mediaVisible&&code==='RECOVERY_COPY_STALE'))clearContent()
    setError(Object.hasOwn(compareErrors,code)?compareErrors[code]:Object.hasOwn(mediaErrors,code)?mediaErrors[code]:explain(reason))
   }
  }
  finally{active.current=false;if(live.current){setBusy(false);if(queued.current){queued.current=false;onClose()}}}
 }
 useEffect(()=>{
  live.current=true
  void run(async()=>{const next=await recoveryCopyApi.sources(projectId);if(next.projectId!==projectId||next.canActivate!==false)throw Error('RECOVERY_COPY_INVALID');if(live.current)setSources(next)})
  return()=>{live.current=false;cancel();if(copyToken.current)void recoveryCopyApi.release(copyToken.current).catch(()=>{})}
 },[projectId])
 useEffect(()=>{if(lastClose.current!==closeRequest){lastClose.current=closeRequest;if(active.current){queued.current=true;cancel()}else onClose()}},[closeRequest])
 function clearContent(){setOverview(undefined);setCatalog(undefined);setEntry(undefined);setVersions([]);setBefore(null);setState(undefined);setUnits([]);setAfterUnit(null);setSelection(undefined);setPage(undefined);setAck(false);setStarts([0]);setComparison(undefined);showMedia(false);setMedia(undefined);setMediaEntry(undefined);setPreview(undefined)}
 async function useSource(id:string){
  const chosen=sources?.entries.find(e=>e.report.id===id);if(id&&!chosen?.eligible)return
  clearContent();setSource(undefined)
  if(copyToken.current){await recoveryCopyApi.release(copyToken.current);copyToken.current=null}
  if(chosen)setSource({projectId,backupId:id,copyToken:null,contextHash:chosen.contextHash})
 }
 async function inspect(selected:Source){
  clearContent();const checked=await task(id=>recoveryCopyApi.inspect(selected,id))
  if(checked.contextHash!==selected.contextHash||checked.report.projectId!==projectId||checked.report.id!==selected.backupId||checked.canActivate!==false||checked.readOnly!==true)throw Error('RECOVERY_COPY_INVALID')
  setOverview(checked);setCatalog(checked.content)
 }
 async function loadUnits(next:State){
  if(!source)return
  setState(next);setUnits([]);setAfterUnit(null);setSelection(undefined);setPage(undefined);setAck(false);setStarts([0]);setComparison(undefined)
  const loaded=await task(id=>recoveryCopyApi.read<Units>(source!,{kind:'units',state:next,after:null},id));setUnits(loaded.items);setAfterUnit(loaded.nextAfter)
 }
 async function chooseEntry(item:Entry){
  if(!source||!item.target)return
  setEntry(item);setVersions([]);setBefore(null);setState(undefined);setUnits([]);setSelection(undefined);setPage(undefined);setAck(false);setStarts([0]);setComparison(undefined)
  const loaded=await task(id=>recoveryCopyApi.read<Versions>(source!,{kind:'versions',target:item.target!,before:null},id));setVersions(loaded.items);setBefore(loaded.nextBefore)
  await loadUnits({target:item.target,historyId:null})
 }
 async function loadText(selected:Selection,start:number){
  if(!source)return
  setAck(false);const loaded=validPage(await task(id=>recoveryCopyApi.read<TextPage>(source!,{kind:'text',selection:selected,start},id)),start)
  if(start!==0&&page&&(page.sha256!==loaded.sha256||page.bytes!==loaded.bytes||page.utf16Units!==loaded.utf16Units))throw Error('RECOVERY_COPY_STALE')
  setSelection(selected);setPage(loaded)
 }
 async function loadComparison(pair: ComparePair, numbers: CheckpointNumbers) {
  if (!source) return
  setAck(false)
  setComparison(undefined)
  try {
   const response = await task(id => recoveryCopyApi.read<CompareReply>(source, { kind: 'compare', pair }, id))
   const checked = await validComparison(response, source, pair, numbers)
   if (live.current && !queued.current) setComparison(checked)
  } catch (reason) {
   const code = reason instanceof Error ? reason.message : String(reason)
   if (code === 'RECOVERY_COPY_STALE') clearContent()
   throw reason
  }
 }
 async function loadMedia(after:string|null){
  if(!source)return
  setAck(false);setComparison(undefined);setMediaEntry(undefined);setPreview(undefined);showMedia(true)
  if(after===null)setMedia(undefined)
  try{
   const page=validMediaPage(await task(id=>recoveryCopyApi.read<MediaCatalog>(source,{kind:'media',after},id)),after)
   if(live.current&&!queued.current)setMedia(after!==null&&media?{...page,items:[...media.items,...page.items]}:page)
  }catch(reason){
   if(reason==='RECOVERY_COPY_STALE'||(reason instanceof Error&&reason.message==='RECOVERY_COPY_STALE'))clearContent()
   throw reason
  }
 }
 async function chooseMedia(item:MediaEntry){
  if(!source)return
  setMediaEntry(item);setPreview(undefined)
  if(!item.canPreview)return
  const image=await task(id=>recoveryCopyApi.read<MediaImage>(source,{kind:'image',selection:{target:item.target,expectedSha256:item.sha256}},id))
  const src=imageSource(image,item)
  if(live.current&&!queued.current)setPreview(src)
 }
 const labels:Record<string,string>={novel:'小说正文',screenplay:'剧本元素',variant:'正文变体'}
 return <section className="preservation-inspector" onKeyDown={e=>{if(e.ctrlKey&&e.code==='KeyW'){e.preventDefault();if(active.current){queued.current=true;cancel()}else onClose()}}}>
  <header><strong>{sources?.title??'已登记项目'} · 保全副本只读检查</strong><span className="spacer"/><button disabled={busy} onClick={onClose}>返回项目库</button></header>
  <div className="preservation-scroll scroll"><p>{sources?.diagnostic??'从本机登记读取保全来源，不要求故障原项目可打开。'}</p>
   <label>本机已登记保全记录<select aria-label="保全记录" value={source?.backupId??''} disabled={busy} onChange={e=>{const id=e.target.value;void run(()=>useSource(id))}}>
    <option value="">选择记录…</option>{sources?.entries.map(e=><option key={e.report.id} value={e.report.id} disabled={!e.eligible}>{new Date(e.report.createdAt*1000).toLocaleString()} · {e.report.files} 个文件{e.eligible?'':' · 缺少可信清单摘要'}</option>)}
   </select></label>
   <button disabled={busy} onClick={()=>void run(async()=>{clearContent();setSource(undefined);if(copyToken.current){await recoveryCopyApi.release(copyToken.current);copyToken.current=null}const next=await recoveryCopyApi.sources(projectId);if(next.projectId!==projectId||next.canActivate!==false)throw Error('RECOVERY_COPY_INVALID');setSources(next)})}>重新读取本机记录</button>
   {sources&&!sources.entries.length&&<p>没有本机登记的保全记录。请保留原项目、故障日志及现有副本，不能以相同项目 ID 重新登记。</p>}
   {source&&<div className="actions">
    <button disabled={busy} onClick={()=>void run(async()=>{setComparison(undefined);if(copyToken.current){await recoveryCopyApi.release(copyToken.current);copyToken.current=null}const next={...source,copyToken:null};setSource(next);await inspect(next)})}>核验登记位置的副本</button>
    <button disabled={busy} onClick={()=>void run(async()=>{
     setComparison(undefined)
     const chosen=await recoveryCopyApi.choose(source);if(!chosen)return;if(!live.current){await recoveryCopyApi.release(chosen.token);return}
     if(copyToken.current)await recoveryCopyApi.release(copyToken.current)
     copyToken.current=chosen.token;const next={...source,copyToken:chosen.token};setSource(next);await inspect(next)
    })}>选择恢复出的独立副本并核验</button>
   </div>}
   {overview&&<>
    <p role="status">完整清单与数据库已核验 · 只读 · {overview.report.files} 个文件 · {overview.report.bytes.toLocaleString()} 字节</p><p className="preservation-path">{overview.report.path}</p>
    <div className="actions" role="group" aria-label="保全内容">
     <button type="button" aria-pressed={!mediaVisible} disabled={busy} onClick={()=>{showMedia(false);setMediaEntry(undefined);setPreview(undefined)}}>文稿与历史</button>
     <button type="button" aria-pressed={mediaVisible} disabled={busy} onClick={()=>void run(()=>loadMedia(null))}>视觉素材</button>
    </div>
    {mediaVisible?<PreservedMedia catalog={media} selected={mediaEntry} preview={preview} busy={busy}
     onSelect={item=>void run(()=>chooseMedia(item))} onMore={()=>{if(media?.nextAfter)void run(()=>loadMedia(media.nextAfter))}}/>:<>
    <p>历史列表仅含不可变检查点；增量操作、软删除记录和其他格式继续保留在完整副本中。剧本按原生元素逐段查看，另存保留所选元素的原文字节。</p>
    {!!(catalog?.retainedDocuments||catalog?.retainedVariants)&&<p>另保留软删除文档 {catalog?.retainedDocuments} 份、变体 {catalog?.retainedVariants} 份；本视图不会将其激活。</p>}
    <div className="preservation-grid"><aside><h2>文稿</h2>
     {catalog?.items.map(item=><div key={item.cursor}><button disabled={busy||!item.target} aria-pressed={entry?.cursor===item.cursor} onClick={()=>void run(()=>chooseEntry(item))}>{item.label} · {labels[item.kind]??item.kind}{item.archived?' · 已归档':''}</button>{item.diagnostic&&<p>{item.diagnostic}</p>}</div>)}
     {catalog?.nextAfter&&<button disabled={busy} onClick={()=>void run(async()=>{const next=await task(id=>recoveryCopyApi.read<Catalog>(source!,{kind:'catalog',after:catalog.nextAfter},id));setCatalog({...next,items:[...catalog.items,...next.items]})})}>加载更多文稿</button>}
    </aside><section><h2>{entry?.label??'选择文稿'}</h2>
     {entry?.target&&<label>记录<select aria-label="检查记录" disabled={busy} value={state?.historyId??''} onChange={e=>{const id=e.target.value;void run(()=>loadUnits({target:entry.target!,historyId:id||null}))}}><option value="">保全时的当前稿</option>{versions.map(v=><option key={v.id} value={v.id}>{v.label} · 第 {v.number} 次记录</option>)}</select></label>}
     {before&&entry?.target&&<button disabled={busy} onClick={()=>void run(async()=>{const next=await task(id=>recoveryCopyApi.read<Versions>(source!,{kind:'versions',target:entry.target!,before},id));setVersions(items=>[...items,...next.items]);setBefore(next.nextBefore)})}>加载更早检查点</button>}
     <div className="preservation-units">{units.map(unit=><button key={unit.id} disabled={busy} aria-pressed={selection?.unitId===unit.id} onClick={()=>void run(async()=>{setPage(undefined);setStarts([0]);setComparison(undefined);await loadText({state:state!,unitId:unit.id},0)})}>{unit.label}{unit.archived?' · 已归档章':''}</button>)}
      {afterUnit&&state&&<button disabled={busy} onClick={()=>void run(async()=>{const next=await task(id=>recoveryCopyApi.read<Units>(source!,{kind:'units',state:state!,after:afterUnit},id));setUnits(items=>[...items,...next.items]);setAfterUnit(next.nextAfter)})}>加载更多段落</button>}
     </div>
     {page&&selection&&<>
      <h3>{page.title}</h3><pre aria-label="核验文本">{page.text||'（空白）'}</pre>
      <div className="actions"><button disabled={busy||starts.length<2} onClick={()=>void run(async()=>{const next=starts.slice(0,-1);await loadText(selection,next.at(-1)!);setStarts(next)})}>上一页</button>
       <span>{page.start.toLocaleString()}–{page.end.toLocaleString()} / {page.utf16Units.toLocaleString()} 个文本单位</span>
       <button disabled={busy||page.nextStart===null} onClick={()=>void run(async()=>{const start=page.nextStart!;await loadText(selection,start);setStarts(previous=>[...previous,start])})}>下一页</button>
      </div>
      <label><input type="checkbox" disabled={busy} checked={ack} onChange={e=>setAck(e.target.checked)}/>已核对来源与选中段落，另存此段完整文本</label>
      <button className="primary" disabled={busy||!ack} onClick={()=>void run(async()=>{const path=await task(id=>recoveryCopyApi.export(source!,selection,page.sha256,id));if(path)setMessage('已另存核验文本：'+path)})}>另存整段核验文本</button>
      {source&&<PreservedCompare key={JSON.stringify([source,selection])} source={source} overview={overview}
       selection={selection} versions={versions} hasMore={before!==null} result={comparison} busy={busy}
       onClear={()=>setComparison(undefined)} onCompare={(pair,numbers)=>void run(()=>loadComparison(pair,numbers))}/>}
     </>}
    </section></div></>}
   </>}
  </div>
  {error&&<p className="notice error" role="alert">{error}</p>}{message&&<p role="status">{message}</p>}
  <footer><span>{busy?'正在核验…':'只读检查不授予项目写权限'}</span>{busy&&<button disabled={!job.current} onClick={cancel}>取消当前操作</button>}</footer>
 </section>
}
