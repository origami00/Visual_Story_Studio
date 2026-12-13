import {variantNative,type Catalog,type Node} from '../variants/native'
import {openScreenplay} from '../screenplay/native'
import type {ScriptSnapshot} from '../screenplay/session'
export type NodeWritingTarget={nodeId:string;nodeRevision:number;variantId:string;revision:number}&({kind:'variant'}|{kind:'screenplay';documentId:string;sourceVariantId:string})
export type NodeWritingDestination={kind:'variant';catalog:Catalog;variantId:string}|{kind:'screenplay';snapshot:ScriptSnapshot}
export interface NodeWritingOrigin {projectId:string;workId:string;documentId:string;chapterId:string;nodeId:string;scene:boolean}
const changed='节点或文稿已经变化，请重新读取后选择。'
export function exactNode(catalog:Catalog,nodeId:string):Node|undefined{
 const nodes=catalog.nodes.filter(n=>n.id===nodeId)
 if(nodes.length>1)throw Error(changed)
 return nodes[0]
}
function verify(catalog:Catalog,projectId:string,workId:string,target:NodeWritingTarget){
 const node=exactNode(catalog,target.nodeId)
 if(!node||node.revision!==target.nodeRevision)throw Error(changed)
 if(target.kind==='variant'){
  const rows=node.variants.filter(v=>v.id===target.variantId&&v.nodeId===node.id&&v.projectId===projectId&&v.workId===workId&&v.revision===target.revision)
  if(rows.length!==1)throw Error(changed)
 }else{
  const rows=node.screenplays?.filter(v=>v.documentId===target.documentId&&v.variantId===target.variantId&&v.sourceVariantId===target.sourceVariantId&&v.revision===target.revision)??[]
  if(rows.length!==1)throw Error(changed)
 }
}
/** Existing native catalog remains the identity authority; no title/order fallback. */
export async function resolveNodeWriting(projectId:string,workId:string,target:NodeWritingTarget):Promise<NodeWritingDestination>{
 const catalog=await variantNative.list(projectId,workId)
 verify(catalog,projectId,workId,target)
 if(target.kind==='variant')return {kind:'variant',catalog,variantId:target.variantId}
 const snapshot=await openScreenplay(projectId,target.documentId)
 if(snapshot.kind!=='screenplay'||snapshot.projectId!==projectId||snapshot.workId!==workId||snapshot.documentId!==target.documentId||snapshot.revision!==target.revision)throw Error(changed)
 verify(await variantNative.list(projectId,workId),projectId,workId,target)
 return {kind:'screenplay',snapshot}
}
