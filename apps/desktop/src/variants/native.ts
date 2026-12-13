import type { ScriptSnapshot } from '../screenplay/session'
import { creativeNative } from '../creativeRecovery'
import { invoke } from '@tauri-apps/api/core'
export interface Variant {
  id:string;nodeId:string;workId:string;projectId:string;name:string;revision:number;nodeRevision:number;
  isPrimary:boolean;text:string;reference:boolean;blockId:string;blockRevision:number;ownerVariantId:string
}
export interface NodeScreenplay {
  documentId:string; title:string; variantId:string; sourceVariantId:string; revision:number
}
export interface CreateNodeScreenplay {
  projectId:string; workId:string; nodeId:string; sourceVariantId:string; title:string
  expectedNodeRevision:number; expectedSourceRevision:number; expectedBlockRevision:number
  seedFromText:boolean; commandId:string
}
export interface Node {id:string;title:string;revision:number;variants:Variant[];screenplays?:NodeScreenplay[]}
export interface Catalog {nodes:Node[];relations:{sourceVariantId:string;targetVariantId:string;relationType:string}[]}
export interface Version {id:string;number:number;kind:string;snapshot:Variant}
export interface Edit {
  projectId:string;workId:string;nodeId:string;variantId:string;expectedRevision:number;expectedBlockRevision:number;
  text:string;copyOnWrite:boolean;restoreRevisionId:string|null;commandId:string
}
export interface Create {
  projectId:string;workId:string;nodeId:string;expectedNodeRevision:number;name:string;mode:'blank'|'copy'|'reference';
  sourceVariantId:string|null;expectedSourceRevision:number|null;expectedSourceBlockRevision:number|null;
  relationType:'derived_from'|'copied_from'|'translated_from'|'references'|null;commandId:string
}
export interface Primary {
  projectId:string;workId:string;nodeId:string;variantId:string;expectedRevision:number;expectedNodeRevision:number;
  previousPrimaryId:string|null;expectedPreviousRevision:number|null;commandId:string
}
export interface VariantHost {save(request:Edit):Promise<Variant>;check(request:Edit):Promise<Variant|null>;stage?(request:Edit):Promise<void>;clear?(current:Variant):Promise<void>}
export const variantNative = {
  stage:(request:Edit)=>creativeNative.stage(request.projectId,{kind:'variant',workId:request.workId,nodeId:request.nodeId,variantId:request.variantId,expectedRevision:request.expectedRevision,expectedBlockRevision:request.expectedBlockRevision,text:request.text,copyOnWrite:request.copyOnWrite},request.commandId),
  clear:(current:Variant)=>creativeNative.clear(current.projectId,'content_variant',current.id,current.revision),
  list:(projectId:string,workId:string)=>invoke<Catalog>('list_variants',{projectId,workId}),
  createScreenplay:(request:CreateNodeScreenplay)=>invoke<ScriptSnapshot>('create_node_screenplay',{request}),
  create:(request:Create)=>invoke<Variant>('create_variant',{request}),
  save:(request:Edit)=>invoke<Variant>('save_variant',{request}),
  check:(request:Edit)=>invoke<Variant|null>('check_variant_save',{request}),
  primary:(request:Primary)=>invoke<Variant>('set_primary_variant',{request}),
  history:(projectId:string,workId:string,variantId:string)=>invoke<Version[]>('variant_history',{projectId,workId,variantId}),
}
