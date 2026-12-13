// Synthetic renderer exercise only. No project files or browser persistence.
import { createRoot } from 'react-dom/client'
import { useState } from 'react'
import { VariantStudio } from '../src/variants/VariantStudio'
import type { Catalog, Edit, Variant } from '../src/variants/native'
import '../src/studio.css'
if (!import.meta.env.DEV || location.hostname!=='127.0.0.1' || location.pathname!=='/tests/variants-fixture.html') throw Error('Dedicated loopback fixture required')
const source:Variant={id:'source',projectId:'project',workId:'work',nodeId:'node',name:'合成原稿',text:'原稿\r\n尾',revision:1,blockRevision:1,nodeRevision:2,isPrimary:true,reference:false,blockId:'block-source',ownerVariantId:'source'}
const reference:Variant={...source,id:'reference',name:'合成引用稿',isPrimary:false,reference:true}
const catalog:Catalog={nodes:[{id:'node',title:'合成故事节点',revision:2,variants:[source,reference]}],relations:[{sourceVariantId:'source',targetVariantId:'reference',relationType:'references'}]}
const attempts:Edit[]=[];const checks:Edit[]=[];const receipts=new Map<string,{request:Edit;result:Variant}>();let lost=true;let closed=false;let buffers:any[]=[];const stages:any[]=[]
function current(id:string){return catalog.nodes.flatMap(n=>n.variants).find(v=>v.id===id)!}
Object.assign(window,{__TAURI_INTERNALS__:{async invoke(command:string,args:Record<string,any>){
 if(command==='list_variants')return structuredClone(catalog)
 if(command==='stage_creative_draft'){
  stages.push(structuredClone(args.request));const body=args.request.body;const base=current(body.variantId)
  if(body.expectedRevision!==base.revision||body.expectedBlockRevision!==base.blockRevision)throw Error('REVISION_CONFLICT')
  buffers=body.text===base.text&&!body.copyOnWrite?[]:[{id:'draft',hash:'synthetic',entityType:'content_variant',targetId:base.id,baseRevision:base.revision,title:base.name,body,createdAt:1,canRestore:true,canDiscard:true}];return
 }
 if(command==='list_creative_drafts')return structuredClone(buffers)
 if(command==='resolve_creative_draft'){buffers=[];return {id:'project',title:'合成',path:'synthetic',works:[]}}

 if(command==='save_variant'){
  const request=args.request as Edit;attempts.push(structuredClone(request));const receipt=receipts.get(request.commandId)
  if(receipt){if(JSON.stringify(receipt.request)!==JSON.stringify(request))throw Error('IDEMPOTENCY_KEY_REUSED');return structuredClone(receipt.result)}
  const base=current(request.variantId);if(base.revision!==request.expectedRevision||base.blockRevision!==request.expectedBlockRevision)throw Error('REVISION_CONFLICT')
  if(base.reference&&!request.copyOnWrite)throw Error('READ_ONLY')
  const after={...base,text:request.text,revision:base.revision+1,blockRevision:request.copyOnWrite?1:base.blockRevision+1,blockId:request.copyOnWrite?'copy-block':base.blockId,reference:false,ownerVariantId:base.id}
  Object.assign(base,after);buffers=[]
  for(const node of catalog.nodes)for(const ref of node.variants)if(ref.reference&&ref.ownerVariantId===base.id){ref.text=after.text;ref.blockRevision=after.blockRevision}
  receipts.set(request.commandId,{request:structuredClone(request),result:structuredClone(after)})
  if(lost){lost=false;throw Error('synthetic lost reply')}
  return structuredClone(after)
 }
 if(command==='check_variant_save'){
  const request=args.request as Edit;checks.push(request);const receipt=receipts.get(request.commandId)
  if(!receipt)return null
  if(JSON.stringify(receipt.request)!==JSON.stringify(request))throw Error('IDEMPOTENCY_KEY_REUSED')
  return structuredClone(receipt.result)
 }
 if(command==='variant_history')return []
 throw Error('Unexpected synthetic command '+command)
}},variantFixture:{state:()=>structuredClone({catalog,attempts,checks,closed,buffers,stages})}})
function Fixture(){const [closeRequest,requestClose]=useState(0);const [mounted,mount]=useState(true);return <>
 <button onClick={()=>requestClose(n=>n+1)}>模拟原生关窗</button>
 {!mounted&&<button onClick={()=>{closed=false;mount(true)}}>重新打开</button>}
 {mounted&&<VariantStudio projectId="project" workId="work" title="合成作品" initial={structuredClone(catalog)} closeRequest={closeRequest} onClose={()=>{closed=true;mount(false)}}/>}
</>}
createRoot(document.getElementById('studio')!).render(<Fixture/>)
