import {invoke} from '@tauri-apps/api/core'
import type {Variant} from '../variants/native'
import type {Work} from '../native'

export interface Source {nodeTitle:string;itemId:string;variant:Variant}
export interface Placement {
  linkId:string;nodeId:string;variantId:string;sourceItemId:string;titleItemId:string|null;bodyItemId:string
}
export interface Layout {
  projectId:string;workId:string;documentId:string;title:string;revision:number;placements:Placement[]
}
export interface Catalog {sources:Source[];sourceHash:string;documents:Layout[]}
export interface Version {id:string;createdAt:number;layout:Layout}
export interface Row {key:string;linkId:string|null;variantId:string;includeTitle:boolean}
export interface Plan {title:string;rows:Row[]}
interface Request {
  projectId:string;workId:string;documentId:string|null;expectedRevision:number;commandId:string;
  title:string;sourceHash:string;choices:Omit<Row,'key'>[]
}
interface Saved {catalog:Catalog;documentId:string;replayed:boolean}

export const assemblyApi={
  list:(projectId:string,workId:string)=>invoke<Catalog>('list_assemblies',{projectId,workId}),
  history:(projectId:string,workId:string,documentId:string)=>
    invoke<Version[]>('assembly_history',{projectId,workId,documentId}),
  save:(request:Request)=>invoke<Saved>('save_assembly',{request}),
}
export function plan(doc?:Layout):Plan {
  return {title:doc?.title ?? '',rows:doc?.placements.map(p=>({
    key:p.linkId,linkId:p.linkId,variantId:p.variantId,includeTitle:!!p.titleItemId,
  })) ?? []}
}
export function choose(variantId:string):Row {
  return {key:crypto.randomUUID(),linkId:null,variantId,includeTitle:true}
}
export function reapply(current:Layout,earlier:Layout,sources:Map<string,Source>):Plan {
  if (earlier.documentId!==current.documentId || earlier.projectId!==current.projectId ||
      earlier.workId!==current.workId || earlier.revision>current.revision) throw Error('历史记录与当前组稿不符。')
  const live=new Map(current.placements.map(p=>[p.linkId,p]))
  const rows=earlier.placements.map(p=>{
    const source=sources.get(p.variantId)
    if(!source || source.variant.nodeId!==p.nodeId || source.itemId!==p.sourceItemId)
      throw Error('历史编排引用的正文已不可用，当前编排未改动。')
    const row=choose(p.variantId)
    if(live.get(p.linkId)?.bodyItemId===p.bodyItemId) row.key=row.linkId=p.linkId
    row.includeTitle=!!p.titleItemId
    return row
  })
  return {rows,title:earlier.title}
}
export function move(rows:Row[],from:number,to:number):Row[] {
  if(from===to || from<0 || to<0 || from>=rows.length || to>=rows.length) return rows
  const result=rows.slice()
  result.splice(to,0,...result.splice(from,1))
  return result
}
export function payload(projectId:string,workId:string,doc:Layout|undefined,draft:Plan,hash:string,commandId:string):Request{
  return {projectId,workId,documentId:doc?.documentId??null,expectedRevision:doc?.revision??0,sourceHash:hash,
    title:draft.title.trim(),commandId,choices:draft.rows.map(({linkId,variantId,includeTitle})=>({linkId,variantId,includeTitle}))}
}
export function exportView(doc:Layout,sources:Map<string,Source>):Work{
  // Display labels only. The export service reconstructs the ordered contents
  // from native placement IDs and the digest of the saved variants.
  return {id:doc.workId,documentId:doc.documentId,title:doc.title,revision:doc.revision,sectioned:true,updatedAt:0,
    chapters:doc.placements.map(p=>{
      const src=sources.get(p.variantId)!
      return {id:p.bodyItemId,title:src.nodeTitle+' · '+src.variant.name+(p.titleItemId?'':'（不显示标题）'),
        text:src.variant.text,archived:false,updatedAt:0}
    })}
}
