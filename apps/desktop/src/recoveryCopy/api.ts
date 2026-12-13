import { invoke } from '@tauri-apps/api/core'
export interface Report{id:string;projectId:string;createdAt:number;schema:number;files:number;bytes:number;path:string;manifestSha256:string|null}
export interface Source{projectId:string;backupId:string;copyToken:string|null;contextHash:string}
export interface SourceEntry{report:Report;contextHash:string;eligible:boolean;diagnostic:string|null}
export interface Sources{projectId:string;title:string;entries:SourceEntry[];canActivate:false;diagnostic:string}
export type Target={kind:'novel'|'screenplay';workId:string;documentId:string}|{kind:'variant';workId:string;nodeId:string;variantId:string}
export interface State{target:Target;historyId:string|null}
export interface Selection{state:State;unitId:string}
export interface Entry{cursor:string;label:string;kind:string;archived:boolean;target:Target|null;diagnostic:string|null}
export interface Catalog{items:Entry[];nextAfter:string|null;retainedDocuments:number;retainedVariants:number}
export interface Unit{id:string;label:string;archived:boolean}
export interface Units{items:Unit[];nextAfter:string|null}
export interface Version{id:string;number:number;kind:string;label:string;nextUnitId:string|null}
export interface Versions{items:Version[];nextBefore:number|null}
export interface TextPage{title:string;text:string;sha256:string;bytes:number;utf16Units:number;start:number;end:number;nextStart:number|null}
export interface Overview{report:Report;contextHash:string;readOnly:true;canActivate:false;diagnostic:string;content:Catalog}
export type Read={kind:'catalog';after:string|null}|{kind:'units';state:State;after:string|null}|{kind:'versions';target:Target;before:number|null}|{kind:'text';selection:Selection;start:number}
export const recoveryCopyApi={
 sources:(projectId:string)=>invoke<Sources>('recovery_copy_sources',{projectId}),
 choose:(source:Source)=>invoke<{token:string;path:string}|null>('recovery_copy_choose',{source}),
 inspect:(source:Source,jobId:string=crypto.randomUUID())=>invoke<Overview>('recovery_copy_inspect',{source,jobId}),
 read:<T>(source:Source,request:Read,jobId:string=crypto.randomUUID())=>invoke<T>('recovery_copy_read',{source,request,jobId}),
 export:(source:Source,selection:Selection,expectedSha256:string,jobId:string=crypto.randomUUID())=>invoke<string|null>('recovery_copy_export',{source,selection,expectedSha256,jobId}),
 cancel:(jobId:string)=>invoke<boolean>('backup_cancel',{jobId}),
 release:(token:string)=>invoke<void>('backup_release',{token}),
}
export function validPage(page:TextPage,start:number){
 if(!Number.isSafeInteger(start)||start<0||page.start!==start||!Number.isSafeInteger(page.end)||page.end<start||page.end-start!==page.text.length||page.end>page.utf16Units||!Number.isSafeInteger(page.utf16Units)||page.utf16Units<0||!Number.isSafeInteger(page.bytes)||page.bytes<0||page.bytes<new TextEncoder().encode(page.text).length||!/^[a-f0-9]{64}$/.test(page.sha256)||/[\ud800-\udfff]/u.test(page.text)||(page.nextStart!==null&&page.nextStart!==page.end)||((page.nextStart===null)!==(page.end===page.utf16Units))||(page.end===start&&start<page.utf16Units))throw Error('RECOVERY_COPY_INVALID')
 return page
}
