// Renderer-only synthetic IPC; no native filesystem authority.
import{createRoot}from'react-dom/client'
import{useState}from'react'
import{PreservationInspector}from'../src/recoveryCopy/PreservationInspector'
import type{MediaEntry,Read,Selection,TextPage}from'../src/recoveryCopy/api'
import'../src/studio.css'
if(!import.meta.env.DEV||location.hostname!=='127.0.0.1'||location.pathname!=='/tests/preservation-fixture.html')throw Error('Dedicated loopback fixture required')
const h='a'.repeat(64),target={kind:'novel',workId:'work',documentId:'document'},current='甲'.repeat(8191)+'🙂\r\n保全原文\r尾',historical='旧版🙂\r\n核验历史'
const report={id:'backup',projectId:'project',createdAt:1,schema:28,files:7,bytes:40000,path:'Synthetic/RegisteredBackup',manifestSha256:h}
const catalog={items:[{cursor:'d:document',label:'核验小说',kind:'novel',archived:false,target,diagnostic:null}],nextAfter:null,retainedDocuments:1,retainedVariants:0}
const calls:{command:string;args:any}[]=[],outputs:{selection:Selection;text:string}[]=[]
let stale=false,hold=false,mediaFailure='',release=()=>{},close=()=>{}
async function digest(bytes:Uint8Array<ArrayBuffer>){return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',bytes)),b=>b.toString(16).padStart(2,'0')).join('')}
function hash(text:string){return digest(new TextEncoder().encode(text))}
async function color(color:string){
 const canvas=document.createElement('canvas');canvas.width=1;canvas.height=1
 const pixels=canvas.getContext('2d')!;pixels.fillStyle=color;pixels.fillRect(0,0,1,1)
 const base64=canvas.toDataURL('image/png').split(',')[1]
 const bytes=Uint8Array.from(atob(base64),ch=>ch.charCodeAt(0))
 return {base64,sha256:await digest(bytes),size:bytes.length}
}
const colorEntries=Promise.all([color('#ff0000'),color('#0000ff')]).then(([red,blue])=>{
 const id=(n:number)=>'11111111-2222-4333-8444-'+String(n).padStart(12,'0')
 return Array.from({length:65},(_,i)=>{
  const pixels=i===64?blue:red
  const entry:MediaEntry={cursor:id(i+1),target:{kind:'version',assetId:id(1000),versionId:id(i+1)},
   title:'合成图',sourceName:'同名图.png',version:i+1,mimeType:'image/png',size:pixels.size,
   sha256:pixels.sha256,recordedStatus:'available',canPreview:true}
  return {entry,pixels}
 })
})
Object.assign(window,{__TAURI_INTERNALS__:{async invoke(command:string,args:any){
 calls.push({command,args:structuredClone(args)})
 if(command==='recovery_copy_sources')return{projectId:'project',title:'合成故障项目',entries:[{report,contextHash:h,eligible:true,diagnostic:null},{report:{...report,id:'legacy'},contextHash:h,eligible:false,diagnostic:'无摘要'}],canActivate:false,diagnostic:'只读检查；原故障项目和登记保留。'}
 if(command==='recovery_copy_choose')return{token:'native-readonly-token',path:'Synthetic/RestoredCopy'}
 if(command==='recovery_copy_inspect')return{report:{...report,path:args.source.copyToken?'Synthetic/RestoredCopy':report.path},contextHash:h,readOnly:true,canActivate:false,diagnostic:'只读',content:catalog}
 if(command==='recovery_copy_read'){
  if(hold)await new Promise<void>(resolve=>{release=resolve})
  const request=args.request as Read
  if(request.kind==='media'){
   const items=(await colorEntries).map(x=>x.entry)
   return request.after===null?{items:items.slice(0,64),nextAfter:items[63].cursor}:{items:items.slice(64),nextAfter:null}
  }
  if(request.kind==='image'){
   if(mediaFailure)throw Error(mediaFailure)
   const chosen=(await colorEntries).find(x=>JSON.stringify(x.entry.target)===JSON.stringify(request.selection.target))
   if(!chosen||chosen.entry.sha256!==request.selection.expectedSha256)throw Error('RECOVERY_COPY_STALE')
   return {target:chosen.entry.target,sha256:chosen.entry.sha256,mimeType:'image/png',width:1,height:1,bytesBase64:chosen.pixels.base64}
  }
  if(request.kind==='versions')return{items:[{id:'history',number:1,kind:'manual',label:'封存旧稿',nextUnitId:'chapter'}],nextBefore:null}
  if(request.kind==='units')return{items:[{id:'chapter',label:'第一章',archived:false}],nextAfter:null}
  if(request.kind==='catalog')return catalog
  const text=request.selection.state.historyId?historical:current;let end=Math.min(request.start+8192,text.length)
  if(/[\ud800-\udbff]/.test(text[end-1]??'')||text[end-1]==='\r'&&text[end]==='\n')end++
  return{title:'核验小说 · 第一章',text:text.slice(request.start,end),sha256:await hash(text),bytes:new TextEncoder().encode(text).length,utf16Units:text.length,start:request.start,end,nextStart:end<text.length?end:null} satisfies TextPage
 }
 if(command==='recovery_copy_export'){if(stale)throw Error('RECOVERY_COPY_STALE');const selection=args.selection as Selection;const text=selection.state.historyId?historical:current;if(args.expectedSha256!==await hash(text))throw Error('digest mismatch');outputs.push({selection:structuredClone(selection),text});return'Synthetic/IndependentExport.txt'}
 if(command==='backup_cancel')return true
 if(command==='backup_release')return
 throw Error('Forbidden mock command '+command)
}}})
function Host(){const[opened,setOpened]=useState(true);const[request,setRequest]=useState(0);close=()=>setRequest(v=>v+1);return opened?<PreservationInspector projectId="project" closeRequest={request} onClose={()=>setOpened(false)}/>:<p>已返回项目库，原登记未变</p>}
Object.assign(window,{preservationFixture:{state:()=>({calls,outputs,current,historical}),stale:()=>{stale=true},failImage:(code:string)=>{mediaFailure=code},hold:()=>{hold=true},release:()=>{hold=false;release()},close:()=>close()}})
createRoot(document.getElementById('studio')!).render(<Host/>)
