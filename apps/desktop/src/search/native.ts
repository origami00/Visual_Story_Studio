import { invoke } from '@tauri-apps/api/core'
import type { SearchKind, SearchMode, SearchNavigationTarget, SearchReference } from './navigation'
export interface SearchScope {projectId:string;documentId:string;workId:string}
export interface SearchCatalog {works:{id:string;title:string}[];worlds:{id:string;title:string}[];kinds:SearchKind[]}
export interface SearchEvidence {seed:SearchHit;steps:SearchReference[]}
export interface SearchHit {evidence?:SearchEvidence;id:string;target:SearchNavigationTarget;title:string;field:string;before:string;matched:string;after:string}
export interface SearchPage {snapshotId:string;requestId:string;hits:SearchHit[];offset:number;nextOffset:number|null;capturedCount:number;limited:boolean;skipped:number;catalog:SearchCatalog}
export interface SearchResolution {hit:SearchHit;references:SearchReference[];referencesLimited:boolean}
export interface SearchQuery extends SearchScope {mode?:SearchMode;requestId:string;text:string;filterWorkId:string|null;worldId:string|null;kinds:SearchKind[]}
export interface SearchApi {
 catalog:(scope:SearchScope)=>Promise<SearchCatalog>
 search:(request:SearchQuery)=>Promise<SearchPage>
 page:(projectId:string,snapshotId:string,offset:number)=>Promise<SearchPage>
 resolve:(projectId:string,snapshotId:string,hitId:string)=>Promise<SearchResolution>
 follow:(projectId:string,snapshotId:string,hitId:string,referenceId:string)=>Promise<SearchNavigationTarget>
 origin:(projectId:string,snapshotId:string)=>Promise<SearchNavigationTarget>
 cancel:(projectId:string,requestId:string)=>Promise<unknown>
 release:(projectId:string,snapshotId:string)=>Promise<unknown>
}
export const searchApi:SearchApi={
 catalog:scope=>invoke('project_search_catalog',{scope}),
 search:request=>invoke('project_search',{request}),
 page:(projectId,snapshotId,offset)=>invoke('project_search_page',{request:{projectId,snapshotId,offset}}),
 resolve:(projectId,snapshotId,hitId)=>invoke('project_search_resolve',{request:{projectId,snapshotId,hitId}}),
 follow:(projectId,snapshotId,hitId,referenceId)=>invoke('project_search_follow',{request:{projectId,snapshotId,hitId,referenceId}}),
 origin:(projectId,snapshotId)=>invoke('project_search_return',{projectId,snapshotId}),
 cancel:(projectId,requestId)=>invoke('project_search_cancel',{projectId,requestId}),
 release:(projectId,snapshotId)=>invoke('project_search_release',{projectId,snapshotId}),
}
