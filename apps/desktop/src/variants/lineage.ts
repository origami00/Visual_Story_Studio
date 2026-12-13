import type { Catalog, Variant } from './native'
export const relationLabels:Record<string,string>={derived_from:'派生',copied_from:'复制',translated_from:'翻译',references:'引用',alternative_to:'平行版本'}
const ancestral=new Set(['derived_from','copied_from','translated_from'])
export const LINEAGE_LIMITS={variants:2048,relations:8192,visible:256} as const
export interface LineageEntry {id:string;name:string;nodeTitle:string;depth:number;variant?:Variant;kind:'prose'|'screenplay'|'unavailable'}
export interface Lineage {current:LineageEntry & {variant:Variant};ancestors:LineageEntry[];descendants:LineageEntry[];relations:Catalog['relations'];entries:Map<string,LineageEntry>}
export class LineageError extends Error {}
const fail=():never=>{throw new LineageError('谱系目录失效或结构不受支持，请关闭后重新打开。')}
const positive=(n:number)=>Number.isSafeInteger(n)&&n>0
/** Relations identify variants, never the exact revision from which a draft was derived. */
export function buildLineage(catalog:Catalog,projectId:string,workId:string,nodeId:string,variantId:string):Lineage {
  if(!catalog||!Array.isArray(catalog.nodes)||!Array.isArray(catalog.relations)||catalog.nodes.length>LINEAGE_LIMITS.variants||catalog.relations.length>LINEAGE_LIMITS.relations)fail()
  const entries=new Map<string,LineageEntry>(),nodes=new Set<string>()
  for(const node of catalog.nodes){
    if(!node.id||nodes.has(node.id)||!positive(node.revision)||typeof node.title!=='string'||!Array.isArray(node.variants))fail()
    if(node.screenplays!==undefined&&!Array.isArray(node.screenplays))fail()
    if(node.variants.length+(node.screenplays?.length??0)>LINEAGE_LIMITS.variants-entries.size)fail()
    nodes.add(node.id)
    for(const v of node.variants){
      if(!v.id||entries.has(v.id)||v.nodeId!==node.id||v.projectId!==projectId||v.workId!==workId||typeof v.text!=='string'||typeof v.name!=='string'||!positive(v.revision)||!positive(v.blockRevision)||!positive(v.nodeRevision)||typeof v.reference!=='boolean'||typeof v.isPrimary!=='boolean'||!v.blockId||!v.ownerVariantId)fail()
      entries.set(v.id,{id:v.id,name:v.name,nodeTitle:node.title,depth:0,variant:v,kind:'prose'})
    }
    for(const s of node.screenplays??[]){
      if(!s.variantId||entries.has(s.variantId)||!s.documentId||typeof s.title!=='string'||!positive(s.revision))fail()
      entries.set(s.variantId,{id:s.variantId,name:s.title,nodeTitle:node.title,depth:0,kind:'screenplay'})
    }
    if(entries.size>LINEAGE_LIMITS.variants)fail()
  }
  const current=entries.get(variantId)
  if(!current?.variant||current.variant.nodeId!==nodeId)fail()
  const parents=new Map<string,string[]>(),children=new Map<string,string[]>(),seen=new Set<string>(),indegree=new Map<string,number>()
  for(const r of catalog.relations){
    if(!r.sourceVariantId||!r.targetVariantId||!Object.hasOwn(relationLabels,r.relationType))fail()
    const key=JSON.stringify([r.sourceVariantId,r.targetVariantId,r.relationType]);if(seen.has(key))fail();seen.add(key)
    for(const id of [r.sourceVariantId,r.targetVariantId]){
      if(!entries.has(id))entries.set(id,{id,name:'不可读的保留端点',nodeTitle:'未提供正文',depth:0,kind:'unavailable'})
      if(!indegree.has(id))indegree.set(id,0)
    }
    if(!ancestral.has(r.relationType))continue
    if(!parents.has(r.targetVariantId))parents.set(r.targetVariantId,[])
    if(!children.has(r.sourceVariantId))children.set(r.sourceVariantId,[])
    parents.get(r.targetVariantId)!.push(r.sourceVariantId)
    children.get(r.sourceVariantId)!.push(r.targetVariantId)
    indegree.set(r.targetVariantId,indegree.get(r.targetVariantId)!+1)
  }
  // Iterative cycle detection includes retained, currently unreadable endpoints.
  const queue=[...indegree].filter(([,n])=>n===0).map(([id])=>id)
  for(let i=0;i<queue.length;i++)for(const id of children.get(queue[i])??[]){const n=indegree.get(id)!-1;indegree.set(id,n);if(!n)queue.push(id)}
  if(queue.length!==indegree.size)fail()
  function walk(edges:Map<string,string[]>){
    const visited=new Set([variantId]),pending=[{id:variantId,depth:0}],result:LineageEntry[]=[]
    for(let i=0;i<pending.length;i++)for(const id of edges.get(pending[i].id)??[]){
      if(visited.has(id))continue;visited.add(id)
      if(result.length>=LINEAGE_LIMITS.visible)throw new LineageError('谱系超过单次浏览预算，请从更近的变体打开。')
      const next={...entries.get(id)!,depth:pending[i].depth+1};result.push(next);pending.push(next)
    }
    return result
  }
  return {current:current as Lineage['current'],ancestors:walk(parents),descendants:walk(children),relations:catalog.relations,entries}
}
export function ancestorForCompare(lineage:Lineage,id:string):Variant {
  const entry=lineage.ancestors.find(v=>v.id===id)
  if(!entry?.variant)throw new Error('此端点没有可核验的小说正文。')
  return entry.variant
}
