// Renderer-only synthetic IPC. Real SQLite recovery is tested in Rust.
import { createRoot } from 'react-dom/client'
import { useState } from 'react'
import { NativeScreenplay } from '../src/screenplay/NativeScreenplay'
import { CreativeRecoveryDialog } from '../src/CreativeRecoveryDialog'
import { creativeNative, type CreativeDraft, type ResolveCreative } from '../src/creativeRecovery'
import type { SaveRequest,ScriptSnapshot } from '../src/screenplay'
import type { RestoreScript,ScriptVersion } from '../src/screenplay/native'
import '../src/studio.css'
if(!import.meta.env.DEV||location.hostname!=='127.0.0.1'||location.pathname!=='/tests/recovery-fixture.html')throw Error('Dedicated loopback fixture required')
let saved:ScriptSnapshot={kind:'screenplay',projectId:'project',workId:'work',documentId:'script',revision:1,title:'合成剧本',lines:[{key:'line',kind:'action',text:'磁盘原稿\r\n尾'}]}
let buffers:CreativeDraft[]=[];let holdSave=true;let loseRestore=true
const history:ScriptVersion[]=[{id:'version-initial',number:1,kind:'initial',snapshot:structuredClone(saved)}]
const restores:RestoreScript[]=[];const stages:any[]=[];const resolved:ResolveCreative[]=[]
const receipts=new Map<string,ScriptSnapshot>()
function project(){return{id:'project',title:'合成',path:'synthetic',works:[],creativeDrafts:structuredClone(buffers)}}
Object.assign(window,{__TAURI_INTERNALS__:{async invoke(command:string,args:any){
 if(command==='stage_creative_draft'){
  stages.push(structuredClone(args.request));const body=args.request.body
  if(body.expectedRevision!==saved.revision)throw Error('REVISION_CONFLICT')
  buffers=JSON.stringify(body.lines)===JSON.stringify(saved.lines)?[]:[{id:'draft',hash:'synthetic-hash',entityType:'document',targetId:'script',baseRevision:body.expectedRevision,title:saved.title,body,createdAt:1,canRestore:true,canDiscard:true}];return
 }
 if(command==='list_creative_drafts')return structuredClone(buffers)
 if(command==='save_screenplay'){
  const request=args.request as SaveRequest
  if(holdSave)return await new Promise(()=>{})
  if(request.expectedRevision!==saved.revision)throw Error('REVISION_CONFLICT')
  saved={...saved,revision:saved.revision+1,lines:structuredClone(request.lines)};buffers=[]
  return{kind:request.kind,projectId:request.projectId,workId:request.workId,documentId:request.documentId,commandId:request.commandId,revision:saved.revision}
 }
 if(command==='check_screenplay_save')return null
 if(command==='resolve_creative_draft'){
  const request=args.request as ResolveCreative;resolved.push(request)
  if(!buffers.length)throw Error('RECOVERY_NOT_FOUND')
  if(request.mode==='restore'){
   const draft=buffers[0];if(draft.body.kind!=='screenplay')throw Error('scope')
   history.push({id:'pre-recovery',number:history.length+1,kind:'pre_restore',snapshot:structuredClone(saved)})
   saved={...saved,revision:saved.revision+1,lines:structuredClone([...draft.body.lines])}
   history.push({id:'post-recovery',number:history.length+1,kind:'post_restore',snapshot:structuredClone(saved)})
  }
  buffers=[];return project()
 }
 if(command==='screenplay_history')return structuredClone([...history].reverse())
 if(command==='restore_screenplay'){
  const request=args.request as RestoreScript;restores.push(structuredClone(request));const replay=receipts.get(request.commandId);if(replay)return structuredClone(replay)
  if(request.expectedRevision!==saved.revision)throw Error('REVISION_CONFLICT')
  const version=history.find(v=>v.id===request.versionId);if(!version)throw Error('HISTORY_NOT_FOUND')
  history.push({id:'pre-history',number:history.length+1,kind:'pre_restore',snapshot:structuredClone(saved)})
  saved={...saved,revision:saved.revision+1,lines:structuredClone(version.snapshot.lines)}
  history.push({id:'post-history',number:history.length+1,kind:'post_restore',snapshot:structuredClone(saved)})
  receipts.set(request.commandId,structuredClone(saved));if(loseRestore){loseRestore=false;throw Error('MIGRATION_COMMIT_UNKNOWN')}return structuredClone(saved)
 }
 throw Error('Unexpected synthetic command '+command)
}}})
let crash!:()=>void;let reopen!:()=>void;let requestClose!:()=>void
function Fixture(){
 const[mode,setMode]=useState<'editor'|'recovery'|'closed'>('editor');const[lease,nextLease]=useState(0);const[closeRequest,setClose]=useState(0);const[busy,setBusy]=useState(false);const[error,setError]=useState('')
 crash=()=>{setMode('recovery');holdSave=false};reopen=()=>{nextLease(v=>v+1);setMode('editor')};requestClose=()=>setClose(v=>v+1)
 return <>{mode==='editor'?<NativeScreenplay key={lease} initial={structuredClone(saved)} closeRequest={closeRequest} onClose={()=>setMode('closed')}/>:mode==='recovery'&&buffers[0]?<CreativeRecoveryDialog draft={buffers[0]} projectId="project" busy={busy} error={error} later={()=>setMode('closed')} resolve={async request=>{setBusy(true);try{await creativeNative.resolve(request);reopen();return true}catch(reason){setError(String(reason));return false}finally{setBusy(false)}}}/>:<p>已返回项目库</p>}</>
}
Object.assign(window,{recoveryFixture:{crash:()=>crash(),reopen:()=>reopen(),close:()=>requestClose(),state:()=>structuredClone({saved,buffers,history,restores,stages,resolved})}})
createRoot(document.getElementById('studio')!).render(<Fixture/>)
