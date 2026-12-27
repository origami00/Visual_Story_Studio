// Bounded synthetic producer benchmark. Reuse one project/connection and the
// compiled native service; reported latency includes the local JSON pipe.
import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {performance} from 'node:perf_hooks'
import {startService,finishStudioCleanup} from './studio-native.mjs'

const service=startService('studio_tests::chromium_transport',900000)
const label=process.env.VSS_ACTIVITY_LABEL??'unlabelled'
let failed=false
const count=text=>[...text].filter(c=>!/\s/u.test(c)).length
function delta(before,after){
 const a=[...before],b=[...after];let start=0,end=0
 while(start<a.length&&start<b.length&&a[start]===b[start])start++
 while(end<a.length-start&&end<b.length-start&&a[a.length-1-end]===b[b.length-1-end])end++
 return {inserted:count(b.slice(start,b.length-end).join('')),removed:count(a.slice(start,a.length-end).join(''))}
}
try{
 await service.started
 const call=async(command,args)=>{const reply=await service.request(command,args);assert.equal(reply.error,undefined,`${command}: ${reply.error}`);return reply.value}
 const project=(await call('list_projects',{})).find(p=>p.title==='合成事件项目');assert.ok(project)
 let work=(await call('open_recent',{id:project.id})).works.find(w=>w.title==='远山');assert.ok(work)
 const documentId=work.documentId,workId=work.id
 const query=()=>({projectId:project.id,workId,documentId,expectedRevision:work.revision,sessionStartRevision:1,dayStart:Date.now()-3600000,dayEnd:Date.now()+23*3600000})
 const read=async q=>{const result=await call('writing_activity',{request:q});assert.deepEqual(result.query,q);assert.equal(result.dayComplete,true);assert.equal(result.sessionComplete,q.sessionStartRevision!==null);return result}
 for(const [chapters,saves,bytes] of [[4,4,4096],[24,8,32768],[64,16,16384]]){
  const setup=performance.now()
  while(work.chapters.length<chapters){
   const reply=await call('edit_chapters',{projectId:project.id,documentId,expectedRevision:work.revision,chapterId:work.chapters.at(-1).id,action:{kind:'create',title:`统计合成${work.chapters.length+1}`},commandId:randomUUID()})
   work=reply.work
  }
  const base=await read(query()),texts=new Map(work.chapters.map(c=>[c.id,c.text]));let inserted=0,removed=0
  const body='合成🌊𠮷 mixed text。\r\n'.repeat(Math.floor(bytes/28)+1)
  for(let turn=0;turn<saves;turn++)for(const [index,chapter] of work.chapters.entries()){
   const text=`${body}第${index}章第${turn}次保存。`,change=delta(texts.get(chapter.id),text)
   inserted+=change.inserted;removed+=change.removed
   const revision=await call('save_document',{request:{projectId:project.id,documentId,chapterId:chapter.id,expectedRevision:work.revision,text,commandId:randomUUID()}})
   assert.equal(revision,work.revision+1);work.revision=revision;texts.set(chapter.id,text)
  }
  const setupMs=performance.now()-setup,q=query(),samplesMs=[]
  const totals=report=>report.operations.reduce((n,o)=>({inserted:n.inserted+o.inserted,removed:n.removed+o.removed}),{inserted:0,removed:0})
  for(let sample=0;sample<3;sample++){
   const started=performance.now(),report=await read(q);samplesMs.push(performance.now()-started)
   assert.equal(report.operations.length,base.operations.length+chapters*saves)
   assert.ok(report.operations.every(o=>o.source==='user'))
   const a=totals(report),b=totals(base)
   assert.equal(a.inserted-b.inserted,inserted);assert.equal(a.removed-b.removed,removed)
  }
  const reopened=(await call('open_recent',{id:project.id})).works.find(w=>w.documentId===documentId)
  assert.equal(reopened.revision,work.revision)
  for(const c of reopened.chapters)assert.equal(c.text,texts.get(c.id))
  const report=await read(q);assert.equal(report.operations.length,base.operations.length+chapters*saves)
  if(chapters===4){
   const time=report.operations.at(-1).completedAt
   const day=await read({...q,dayStart:time,dayEnd:time+1,sessionStartRevision:null})
   assert.deepEqual(day.operations,report.operations.filter(o=>o.completedAt===time),'absolute day interval is inclusive at start and exclusive at end')
   assert.ok(day.operations.length>0)
   const start=report.operations[Math.floor(report.operations.length/2)].revision
   const session=await read({...q,dayStart:q.dayStart+86400000,dayEnd:q.dayEnd+86400000,sessionStartRevision:start})
   assert.deepEqual(session.operations,report.operations.filter(o=>o.revision>start),'session excludes its exact starting revision')
   const stale=await service.request('writing_activity',{request:{...q,expectedRevision:q.expectedRevision-1}})
   assert.equal(stale.error,'REVISION_CONFLICT')
  }
  work=reopened
  console.log('VSS_ACTIVITY_PIPE_COST',JSON.stringify({label,chapters,savesPerChapter:saves,revision:work.revision,bodyBytes:[...texts.values()].reduce((n,s)=>n+Buffer.byteLength(s),0),authorSaves:report.operations.length,setupMs,samplesMs,inserted,removed,reopened:true}))
 }
}catch(error){failed=true;throw error}finally{await finishStudioCleanup([()=>service.close()],failed)}
