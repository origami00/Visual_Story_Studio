import {invoke} from '@tauri-apps/api/core'
export interface NodeScriptEntry {documentId:string;variantId:string;nodeId:string;title:string;nodeTitle:string;archived:boolean;documentRevision:number;variantRevision:number;nodeRevision:number;nodeArchived:boolean;currentTemplate:boolean;pendingDraft:boolean}
export interface NodeScriptCatalog {projectId:string;workId:string;entries:NodeScriptEntry[]}
export interface NodeScriptRequest {projectId:string;workId:string;documentId:string;nodeId:string;variantId:string;expectedDocumentRevision:number;expectedVariantRevision:number;expectedNodeRevision:number;action:'archive'|'restore';commandId:string}
export interface NodeScriptOutcome {receipt:{documentId:string;variantId:string;nodeId:string;archived:boolean;revision:number};replayed:boolean;catalog:NodeScriptCatalog}
export const nodeScripts={list:(projectId:string,workId:string)=>invoke<NodeScriptCatalog>('list_node_screenplays',{projectId,workId}),mutate:(request:NodeScriptRequest)=>invoke<NodeScriptOutcome>('mutate_node_screenplay_lifecycle',{request})}
