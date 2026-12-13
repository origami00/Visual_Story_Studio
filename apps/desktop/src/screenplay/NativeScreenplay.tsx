import { lazy, Suspense, useEffect, useMemo, useRef, useState } from 'react'
import { Dialog } from '../UI'
import { DocumentUtilityDialog } from '../DocumentUtilityDialog'
import { explain } from '../native'
import { ScreenplayStudio } from './ScreenplayStudio'
import { useScriptCharacters } from './useScriptCharacters'
import { editorText } from '../lineEndings'
import type { ScriptLocation } from '../search/screenplayLocation'
import type { ScriptGuard } from './useScriptDraft'
import type { ScriptSnapshot } from './session'
import { screenplayHost, screenplayHistory, restoreScreenplay, type RestoreScript, type ScriptVersion } from './native'
const Interchange = lazy(() => import('../interchange/InterchangeWorkspace').then(module => ({default: module.InterchangeWorkspace})))
const HistoryPack=lazy(()=>import('../historyPack/HistoryPackDialog').then(m=>({default:m.HistoryPackDialog})))
const labels:Record<string,string>={initial:'初稿',manual:'保存',pre_restore:'恢复前',post_restore:'恢复后'}
export function NativeScreenplay({initial,initialLocation,closeRequest,onClose,onImported}: {initial:ScriptSnapshot;initialLocation?:ScriptLocation;closeRequest:number;onClose:()=>void;onImported?:(snapshot:ScriptSnapshot)=>void}){
 const [current,setCurrent]=useState(initial)
 const title = useRef<HTMLSpanElement>(null)
 const titleHit = initialLocation?.kind === 'title' ? initialLocation : null
 useEffect(() => {
   if (titleHit) title.current?.focus()
 }, [titleHit])
 const cast=useScriptCharacters(current.projectId)
 const [lease,setLease]=useState(0)
 const [guard,setGuard]=useState<ScriptGuard>({dirty:false,busy:false,pending:false,composing:false,revision:initial.revision})
 const [versions,setVersions]=useState<ScriptVersion[]>([])
 const [selected,select]=useState<ScriptVersion>()
 const [show,setShow]=useState(false)
 const [archiving,setArchiving]=useState(false)
 const archiveTarget=useMemo(()=>({kind:'screenplay' as const,workId:current.workId,documentId:current.documentId}),[current.workId,current.documentId])
 const [exchange,setExchange]=useState(false)
 const [exchangeDirty,setExchangeDirty]=useState(false)
 const [busy,setBusy]=useState(false)
 const unavailable=guard.dirty||guard.busy||guard.pending||guard.composing||busy
 const [error,setError]=useState('')
 const pending=useRef<RestoreScript|undefined>(undefined)
 const closeQueued=useRef(false)
 const lastClose=useRef(closeRequest)
 const [editorClose,requestEditorClose]=useState(0)
 useEffect(()=>{
  if(archiving){lastClose.current=closeRequest;return}
  if(lastClose.current!==closeRequest){lastClose.current=closeRequest;closeQueued.current=true}
  if(closeQueued.current&&!busy&&!pending.current&&!exchangeDirty){closeQueued.current=false;setShow(false);setExchange(false);requestEditorClose(n=>n+1)}
 },[closeRequest,busy,exchangeDirty,archiving])
 async function openHistory(){
  if(unavailable)return
  // A failed refresh must leave no stale version available for restoration.
  setVersions([]);select(undefined);setShow(true);setBusy(true);setError('')
  try{const rows=await screenplayHistory(current.projectId,current.workId,current.documentId);setVersions(rows);select(rows[0])}catch(reason){setError(explain(reason))}finally{setBusy(false)}
 }
 async function restore(){
  if(!selected||busy)return
  const request=pending.current??{projectId:current.projectId,workId:current.workId,documentId:current.documentId,expectedRevision:guard.revision,versionId:selected.id,commandId:crypto.randomUUID()}
  pending.current=request;setBusy(true);setError('')
  try{
   const restored=await restoreScreenplay(request)
   if(restored.kind!=='screenplay'||restored.projectId!==request.projectId||restored.workId!==request.workId||restored.documentId!==request.documentId||restored.revision!==request.expectedRevision+1)throw Error('INVALID_RECEIPT')
   pending.current=undefined;setCurrent(restored);setLease(v=>v+1);setGuard({dirty:false,busy:false,pending:false,composing:false,revision:restored.revision});setShow(false)
  }catch(reason){
   const code=reason instanceof Error?reason.message:String(reason)
   if(['REVISION_CONFLICT','COMMAND_PERMISSION_DENIED','COMMAND_INVALID','HISTORY_NOT_FOUND','HISTORY_INVALID','TARGET_NOT_FOUND'].includes(code))pending.current=undefined
   setError(explain(reason))
  }finally{setBusy(false)}
 }
 const displayTitle = editorText(current.title)
 const range = lease === 0 ? titleHit?.range : null
 return <>
  <div className="variant-header"><span ref={title} tabIndex={-1}>剧本文档 · {range ? <>
   {displayTitle.slice(0, range.start)}<mark>{displayTitle.slice(range.start, range.end)}</mark>{displayTitle.slice(range.end)}
  </> : displayTitle}</span><span className="spacer"/>
   <button type="button" disabled={cast.loading} onClick={cast.refresh}>刷新人物档案</button>
   <button disabled={unavailable} onClick={()=>setExchange(true)}>剧本格式交换</button>
   <button disabled={unavailable} onClick={()=>void openHistory()}>剧本历史</button><button disabled={unavailable} onClick={()=>setArchiving(true)}>历史归档副本</button></div>
  {cast.error&&<p className="story-panel-message" role="status">人物档案暂不可用，已有台本名仍可编辑。</p>}
  <ScreenplayStudio key={lease} initial={current} initialLocation={lease === 0 ? initialLocation : undefined} characters={cast.characters} host={screenplayHost} autoSaveMs={1200} onGuardChange={setGuard} closeRequest={editorClose}
   onClose={()=>{if(busy||pending.current||exchangeDirty)closeQueued.current=true;else onClose()}}/>
  {exchange&&<DocumentUtilityDialog label="剧本格式交换" dirty={exchangeDirty} onClose={()=>setExchange(false)}>
   <Suspense fallback={<p role="status" className="story-panel-message">正在打开剧本格式交换…</p>}>
    <Interchange projectId={current.projectId} workId={current.workId} documentId={current.documentId} documentRevision={guard.revision}
     initialMode="export" onClose={()=>setExchange(false)} onDirtyChange={setExchangeDirty} onImported={onImported}/>
   </Suspense>
  </DocumentUtilityDialog>}
  {archiving&&<Suspense fallback={<p role="status">正在打开历史归档工具…</p>}><HistoryPack returnLabel="返回剧本" projectId={current.projectId} target={archiveTarget} closeRequest={closeRequest} onClose={requested=>{setArchiving(false);if(requested)closeQueued.current=true}}/></Suspense>}
  {show&&<Dialog title="剧本历史" busy={busy||!!pending.current} error={error} close={()=>{if(!pending.current)setShow(false)}}>
   {busy&&!selected&&<p role="status">正在读取剧本历史…</p>}
   {!busy&&!selected&&!error&&<p>当前没有已保存的剧本历史。</p>}
   <div className="variant-history" aria-busy={busy}>{versions.map(version=><button key={version.id} disabled={busy||!!pending.current} aria-pressed={selected?.id===version.id} onClick={()=>select(version)}>第 {version.number} 次记录 · {labels[version.kind]??'历史记录'}</button>)}</div>
   {selected&&<><pre className="creative-recovery-preview">{selected.snapshot.lines.map(line=>line.text).join('\n\n')||'（空白剧本）'}</pre>
    <p>将恢复整个剧本的元素和顺序，追加恢复前后记录，保留当前稿件和后续历史。</p>
    <div className="actions"><button disabled={busy||!!pending.current} onClick={()=>setShow(false)}>返回剧本</button><button disabled={busy} className="primary" onClick={()=>void restore()}>{pending.current?'重试未确认恢复':'追加恢复此剧本'}</button></div>
   </>}
  </Dialog>}
 </>
}
