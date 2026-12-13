import { expect,it } from 'vitest'
import { MergeSession,pageBoundaries } from './session'
import type { CommitRequest,MergeHost,Outcome,Plan,ReviewRequest,Selection } from './native'
const selection:Selection={projectId:'p',target:{kind:'variant',workId:'w',nodeId:'n',variantId:'v',expectedRevision:2,expectedBlockRevision:2,copyOnWrite:false},base:{kind:'variant',variantId:'v',historyId:'base'},incoming:{kind:'variant',variantId:'v',historyId:'right'}}
const h='a'.repeat(64)
const info={label:'合成版本',sha256:h,bytes:1,utf16Units:1,number:1}
const plan:Plan={schema:'vss.three-way-plan.v1',selection,current:info,base:info,incoming:info,planHash:h,lineageNote:'作者确认',merge:{coarse:false,conflicts:1,segments:[{kind:'text',text:'前',source:'base'},{kind:'conflict',id:'c',base:'基线',left:'左',right:'右',startUtf16:1,endUtf16:3}]}}
const result:Outcome={kind:'variant',variant:{id:'v',nodeId:'n',workId:'w',projectId:'p',name:'合成',revision:3,nodeRevision:1,isPrimary:false,text:'前右',reference:false,blockId:'b',blockRevision:3,ownerVariantId:'v'}}
async function digest(text:string){return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(text))),b=>b.toString(16).padStart(2,'0')).join('')}
function host(commit:MergeHost['commit']=async()=>result):MergeHost{return{async review(request){return{planHash:request.planHash,resultHash:await digest('前右'),reviewHash:h,text:'前右',bytes:6,utf16Units:2}},commit,async current(){return result}}}
it('requires explicit lineage, every conflict and a native result preview before saving',async()=>{
 const session=new MergeSession(plan,selection,host(),()=> 'command')
 await expect(session.prepareReview()).rejects.toThrow('MERGE_LINEAGE_UNCONFIRMED');session.confirmLineage(true);await expect(session.prepareReview()).rejects.toThrow('MERGE_UNRESOLVED');session.choose({id:'c',pick:'right',text:null});await expect(session.commit(true)).rejects.toThrow('MERGE_PREVIEW_REQUIRED');await session.prepareReview();await expect(session.commit(false)).rejects.toThrow('MERGE_PREVIEW_REQUIRED');expect((await session.commit(true)).kind).toBe('variant')
})
it('keeps the exact commit envelope after response loss and freezes further choices',async()=>{
 const calls:CommitRequest[]=[];let lost=true
 const session=new MergeSession(plan,selection,host(async request=>{calls.push(request);if(lost){lost=false;throw Error('unknown')}return result}),()=> 'fixed-command')
 session.confirmLineage(true);session.choose({id:'c',pick:'right',text:null});await session.prepareReview();await expect(session.commit(true)).rejects.toThrow('unknown');expect(session.pending).toBe(true);expect(()=>session.choose({id:'c',pick:'left',text:null})).toThrow('MERGE_PENDING');await session.commit(true);expect(calls[1]).toEqual(calls[0]);expect(session.committed).toBe(true)
})
it('invalidates a preview after any choice change and rejects a wrong-target acknowledgement',async()=>{
 const session=new MergeSession(plan,selection,host(async()=>({...result,kind:'variant',variant:{...result.variant,id:'other'}} as Outcome)),()=> 'command')
 session.confirmLineage(true);session.choose({id:'c',pick:'right',text:null});await session.prepareReview();session.choose({id:'c',pick:'custom',text:'另稿'});expect(session.review).toBeUndefined();await expect(session.commit(true)).rejects.toThrow('MERGE_PREVIEW_REQUIRED');session.choose({id:'c',pick:'right',text:null});await session.prepareReview();await expect(session.commit(true)).rejects.toThrow('MERGE_RECEIPT_INVALID');expect(session.pending).toBe(true)
})
it('rejects a preview with a body/hash mismatch or another workspace selection',async()=>{
 expect(()=>new MergeSession({...plan,selection:{...selection,projectId:'other'}},selection,host(),()=> 'id')).toThrow('MERGE_INVALID')
 const invalid=host();invalid.review=async(request:ReviewRequest)=>({planHash:request.planHash,resultHash:h,reviewHash:h,text:'被偷换正文',bytes:15,utf16Units:5})
 const session=new MergeSession(plan,selection,invalid,()=> 'id');session.confirmLineage(true);session.choose({id:'c',pick:'right',text:null});await expect(session.prepareReview()).rejects.toThrow('MERGE_PREVIEW_INVALID')
})
it('paginates without duplicating or splitting UTF-16 pairs and CRLF',()=>{
 const text='甲🙂\r\n乙🎬\n尾\r';for(const width of [1,2,3,4,4096]){const positions=pageBoundaries(text,width);const pieces=positions.slice(0,-1).map((start,i)=>text.slice(start,positions[i+1]));expect(pieces.join('')).toBe(text);for(const boundary of positions.slice(1,-1)){expect(text[boundary-1]==='\r'&&text[boundary]==='\n').toBe(false);expect(/[\ud800-\udbff]/.test(text[boundary-1])&&/[\udc00-\udfff]/.test(text[boundary])).toBe(false)}}
})
it('keeps novel document and chapter identity through commit and authoritative reread',async()=>{
 const novel:Selection={projectId:'p',target:{kind:'novel',workId:'w',documentId:'doc',chapterId:'chapter',expectedRevision:2},base:{kind:'novel',documentId:'doc',chapterId:'chapter',historyId:'base'},incoming:{kind:'novel',documentId:'doc',chapterId:'chapter',historyId:'right'}}
 const saved:Outcome={kind:'novel',chapterId:'chapter',work:{id:'w',documentId:'doc',title:'合成小说',sectioned:true,revision:3,updatedAt:1,chapters:[{id:'chapter',title:'合成章',archived:false,text:'前右',updatedAt:1},{id:'sibling',title:'相邻章',archived:false,text:'应保持',updatedAt:1}]}}
 const io=host(async()=>saved);io.current=async()=>saved
 const session=new MergeSession({...plan,selection:novel},novel,io,()=> 'novel-command');session.confirmLineage(true);session.choose({id:'c',pick:'right',text:null});await session.prepareReview();expect(await session.commit(true)).toEqual(saved);expect(await session.freshCurrent()).toEqual(saved)
 io.current=async()=>({...saved,chapterId:'sibling'});await expect(session.freshCurrent()).rejects.toThrow('MERGE_RECEIPT_INVALID')
})
