import type { Choice,CommitRequest,MergeHost,MergeTarget,Outcome,Plan,Review,ReviewRequest,Selection } from './native'
export function canonical(value:unknown):string{
 if(Array.isArray(value))return '['+value.map(canonical).join(',')+']'
 if(value!==null&&typeof value==='object')return '{'+Object.keys(value).sort().filter(key=>(value as Record<string,unknown>)[key]!==undefined).map(key=>JSON.stringify(key)+':'+canonical((value as Record<string,unknown>)[key])).join(',')+'}'
 return JSON.stringify(value)
}
const hash=(value:unknown):value is string=>typeof value==='string'&&/^[a-f0-9]{64}$/.test(value)
async function sha256(text:string){const data=new TextEncoder().encode(text);return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',data)),b=>b.toString(16).padStart(2,'0')).join('')}
function fail(code:string):never{throw Error(code)}
export class MergeSession{
 readonly plan:Plan
 private selected=new Map<string,Choice>()
 private confirmed=false
 private checked?:Review
 private request?:CommitRequest
 private acknowledged=false
 private writing=false
 private locked=false
 constructor(plan:Plan,selection:Selection,private host:MergeHost,private newId:()=>string){
  if(plan.schema!=='vss.three-way-plan.v1'||canonical(plan.selection)!==canonical(selection)||!hash(plan.planHash)||!Array.isArray(plan.merge.segments)||plan.merge.conflicts!==plan.merge.segments.filter(s=>s.kind==='conflict').length)fail('MERGE_INVALID')
  const conflicts=plan.merge.segments.filter(s=>s.kind==='conflict');if(new Set(conflicts.map(s=>s.id)).size!==conflicts.length)fail('MERGE_INVALID')
  this.plan=structuredClone(plan)
 }
 get choices(){return this.plan.merge.segments.flatMap(s=>s.kind==='conflict'&&this.selected.has(s.id)?[structuredClone(this.selected.get(s.id)!)]:[])}
 get lineageConfirmed(){return this.confirmed}
 get unresolved(){return this.plan.merge.conflicts-this.selected.size}
 get review(){return this.checked}
 get pending(){return !!this.request&&!this.acknowledged}
 get committed(){return this.acknowledged}
 get frozen(){return this.pending||this.committed||this.writing||this.locked}
 choose(choice:Choice){
  if(this.frozen)fail('MERGE_PENDING')
  if(!this.plan.merge.segments.some(s=>s.kind==='conflict'&&s.id===choice.id)||(choice.pick==='custom')!==(choice.text!==null))fail('MERGE_INVALID')
  this.selected.set(choice.id,structuredClone(choice));this.checked=undefined
 }
 confirmLineage(value:boolean){if(this.frozen)fail('MERGE_PENDING');if(this.confirmed!==value)this.checked=undefined;this.confirmed=value}
 private reviewRequest():ReviewRequest{return{selection:structuredClone(this.plan.selection),planHash:this.plan.planHash,choices:this.choices,confirmedLineage:this.confirmed}}
 async prepareReview(){
  if(this.frozen)fail('MERGE_PENDING');if(!this.confirmed)fail('MERGE_LINEAGE_UNCONFIRMED');if(this.unresolved)fail('MERGE_UNRESOLVED')
  this.writing=true
  try{
   const result=await this.host.review(this.reviewRequest())
   if(result.planHash!==this.plan.planHash||!hash(result.resultHash)||!hash(result.reviewHash)||typeof result.text!=='string'||/[\ud800-\udfff]/u.test(result.text)||result.utf16Units!==result.text.length||result.bytes!==new TextEncoder().encode(result.text).length||await sha256(result.text)!==result.resultHash)fail('MERGE_PREVIEW_INVALID')
   this.checked=structuredClone(result);return this.checked
  }finally{this.writing=false}
 }
 private outcome(value:Outcome,exact:boolean){
  const target=this.plan.selection.target
  if(target.kind==='novel'){
   if(value.kind!=='novel'||value.work.id!==target.workId||value.work.documentId!==target.documentId||value.chapterId!==target.chapterId||!Number.isSafeInteger(value.work.revision)||value.work.revision<target.expectedRevision)fail('MERGE_RECEIPT_INVALID')
   const chapter=value.work.chapters.find(c=>c.id===target.chapterId&&!c.archived);if(!chapter)fail('MERGE_RECEIPT_INVALID')
   if(exact&&(value.work.revision!==target.expectedRevision+1||chapter.text!==this.checked?.text))fail('MERGE_RECEIPT_INVALID')
  }else{
   if(value.kind!=='variant'||value.variant.projectId!==this.plan.selection.projectId||value.variant.workId!==target.workId||value.variant.nodeId!==target.nodeId||value.variant.id!==target.variantId||!Number.isSafeInteger(value.variant.revision)||value.variant.revision<target.expectedRevision)fail('MERGE_RECEIPT_INVALID')
   if(exact&&(value.variant.revision!==target.expectedRevision+1||value.variant.text!==this.checked?.text||value.variant.reference||value.variant.ownerVariantId!==target.variantId||value.variant.blockRevision!==(target.copyOnWrite?1:target.expectedBlockRevision+1)))fail('MERGE_RECEIPT_INVALID')
  }
  return structuredClone(value)
 }
 async commit(confirmedPreview:boolean){
  if(!confirmedPreview)fail('MERGE_PREVIEW_REQUIRED');if(this.writing||this.locked)fail('MERGE_PENDING');if(!this.checked)fail('MERGE_PREVIEW_REQUIRED')
  this.request??={review:this.reviewRequest(),reviewHash:this.checked.reviewHash,commandId:this.newId(),confirmedPreview:true}
  this.writing=true
  try{const result=this.outcome(await this.host.commit(structuredClone(this.request)),true);this.acknowledged=true;return result}
  catch(reason){const code=reason instanceof Error?reason.message:String(reason);if(['REVISION_CONFLICT','IDEMPOTENCY_KEY_REUSED'].includes(code))this.locked=true;throw reason}
  finally{this.writing=false}
 }
 async freshCurrent(){if(this.writing)fail('MERGE_PENDING');return this.outcome(await this.host.current(this.plan.selection.projectId,structuredClone(this.plan.selection.target)),false)}
 exportDraft(){return JSON.stringify({schema:'vss.merge-draft.v1',plan:this.plan,choices:this.choices,confirmedLineage:this.confirmed,review:this.checked,pendingCommand:this.request},null,2)}
}
export function pageBoundaries(text:string,units=4096):number[]{
 if(!Number.isSafeInteger(units)||units<1)fail('MERGE_INVALID')
 const boundaries=[0]
 while(boundaries.at(-1)!<text.length){const start=boundaries.at(-1)!;let end=Math.min(start+units,text.length);if(end<text.length&&((text.charCodeAt(end-1)>=0xd800&&text.charCodeAt(end-1)<=0xdbff&&text.charCodeAt(end)>=0xdc00&&text.charCodeAt(end)<=0xdfff)||(text[end-1]==='\r'&&text[end]==='\n')))end++;boundaries.push(end)}
 return boundaries
}
