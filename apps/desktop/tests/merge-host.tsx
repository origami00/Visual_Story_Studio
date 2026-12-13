// Renderer-only synthetic IPC. True SQLite, CAS and lineage tests live in Rust.
import { createRoot } from 'react-dom/client'
import { useState } from 'react'
import { AdvancedMergeStudio } from '../src/advancedHistory/AdvancedMergeStudio'
import type { CommitRequest,MergeTarget,Outcome,Plan,ReviewRequest,Selection } from '../src/advancedHistory/native'
import '../src/studio.css'
if(!import.meta.env.DEV||location.hostname!=='127.0.0.1'||location.pathname!=='/tests/merge-fixture.html')throw Error('Dedicated loopback fixture required')
const target:MergeTarget={kind:'variant',workId:'work',nodeId:'node',variantId:'variant',expectedRevision:2,expectedBlockRevision:2,copyOnWrite:false}
const h='a'.repeat(64),prefix='合成🙂\r\n'.repeat(1000)
const info={label:'合成可信版本',sha256:h,bytes:1,utf16Units:1,number:1}
const commits:CommitRequest[]=[];const reviews:ReviewRequest[]=[];const exports:string[]=[];let lost=true
let saved:Outcome={kind:'variant',variant:{id:'variant',nodeId:'node',workId:'work',projectId:'project',name:'合成',revision:2,nodeRevision:1,isPrimary:true,text:'现稿',reference:false,blockId:'block',blockRevision:2,ownerVariantId:'variant'}}
const receipts=new Map<string,Outcome>();const sources=[{reference:{kind:'variant',variantId:'variant',historyId:'incoming'},label:'第 2 次输入',number:2},{reference:{kind:'variant',variantId:'variant',historyId:'base'},label:'第 1 次基线',number:1}]
const text=(request:ReviewRequest)=>prefix+(request.choices[0]?.pick==='custom'?request.choices[0].text:request.choices[0]?.pick==='right'?'输入🙂\r\n尾':request.choices[0]?.pick==='base'?'基线':'现稿')
async function sha(text:string){return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(text))),b=>b.toString(16).padStart(2,'0')).join('')}
Object.assign(window,{__TAURI_INTERNALS__:{async invoke(command:string,args:any){
 if(command==='merge_sources')return {options:structuredClone(sources),variants:[{id:'variant',name:'合成变体'}],nextBefore:null}
 if(command==='merge_preview'){const selection=args.request as Selection;return {schema:'vss.three-way-plan.v1',selection,current:info,base:info,incoming:info,planHash:h,lineageNote:'需由作者确认共同基线与记录的派生谱系。',merge:{coarse:false,conflicts:1,segments:[{kind:'text',text:prefix,source:'base'},{kind:'conflict',id:'conflict-1',base:'基线',left:'现稿',right:'输入🙂\r\n尾',startUtf16:prefix.length,endUtf16:prefix.length+2}]}} satisfies Plan}
 if(command==='merge_review'){const request=args.request as ReviewRequest;reviews.push(structuredClone(request));const body=text(request);return {planHash:h,reviewHash:h,resultHash:await sha(body),text:body,bytes:new TextEncoder().encode(body).length,utf16Units:body.length}}
 if(command==='merge_commit'){
  const request=args.request as CommitRequest;commits.push(structuredClone(request));const old=receipts.get(request.commandId);if(old)return structuredClone(old)
  if(!request.confirmedPreview||!request.review.confirmedLineage)throw Error('missing confirmation')
  if(saved.kind!=='variant')throw Error('scope')
  saved={kind:'variant',variant:{...saved.variant,text:text(request.review),revision:3,blockRevision:3}};receipts.set(request.commandId,structuredClone(saved));if(lost){lost=false;throw Error('合成响应丢失')}return structuredClone(saved)
 }
 if(command==='merge_current')return structuredClone(saved)
 if(command==='export_draft'){exports.push(args.text);return 'synthetic'}
 throw Error('Unexpected mock command '+command)
}}})
let close=()=>{};let reopen=()=>{}
function Host(){const [opened,setOpened]=useState(true);const [closeRequest,setClose]=useState(0);close=()=>setClose(v=>v+1);reopen=()=>{setClose(0);setOpened(true)};return opened?<AdvancedMergeStudio projectId="project" target={target} title="合成文稿" closeRequest={closeRequest} onFinished={async()=>setOpened(false)}/>:<p>已重读现稿并返回文稿</p>}
Object.assign(window,{mergeFixture:{state:()=>({saved,commits,reviews,exports}),close:()=>close(),reopen:()=>reopen()}})
createRoot(document.getElementById('studio')!).render(<Host/> )
