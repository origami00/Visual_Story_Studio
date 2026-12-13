import {invoke} from '@tauri-apps/api/core'
import {validPage,type TextPage} from '../recoveryCopy/api'
import type {Layout} from '../assembly/model'
export type Target={kind:'novel'|'screenplay'|'assembly';workId:string;documentId:string}|{kind:'variant';workId:string;nodeId:string;variantId:string}
export type {TextPage}
export interface Request{projectId:string;target:Target;versionIds:string[]}
export interface Unit{id:string;title:string;textHash:string}
export interface Version{id:string;number:number;parent:string|null;snapshotHash:string;rowHash:string;selected:boolean;units:Unit[];arrangement?:Layout}
export interface Summary{sha256:string;projectId:string;target:Target;versions:Version[];sourceBytes:number;uniqueBytes:number;jsonBytes:number;packageBytes:number;evidenceRows:number;readOnly:true;sourceAuthenticated:boolean;limitations?:string[]}
export interface Preview{token:string;summary:Summary}
export interface Listed{id:string;number:number;kind:string;label:string}
export interface Listing{items:Listed[];nextBefore:number|null}
export interface Comparison{allEqual:boolean;versions:{id:string;equal:boolean}[];diagnostic:string}
export const packApi={
 list:(projectId:string,target:Target,before:number|null)=>invoke<Listing>('history_pack_list',{projectId,target,before}),
 preview:(request:Request,jobId:string)=>invoke<Preview>('history_pack_preview',{request,jobId}),
 write:(token:string,expectedSha256:string,confirmed:boolean,jobId:string)=>invoke<{path:string;sha256:string;bytes:number}|null>('history_pack_write',{input:{token,expectedSha256,confirmed,jobId}}),
 open:(jobId:string)=>invoke<Preview|null>('history_pack_open',{jobId}),
 read:(token:string,versionId:string,unitId:string,start:number,jobId:string)=>invoke<TextPage>('history_pack_read',{request:{token,versionId,unitId,start,jobId}}),
 compare:(projectId:string,token:string,jobId:string)=>invoke<Comparison>('history_pack_compare',{projectId,token,jobId}),
 release:(token:string)=>invoke<void>('history_pack_release',{token}),
 cancel:(jobId:string)=>invoke<boolean>('cancel_export',{jobId}),
}
const uuid=(s:string)=>typeof s==='string'&&/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(s)
const unitKey=(s:string,kind:Target['kind'])=>kind==='screenplay'?typeof s==='string'&&!!s.trim()&&new TextEncoder().encode(s).length<=256&&!s.includes('\0'):uuid(s)
const sha=(s:string)=>typeof s==='string'&&/^[a-f0-9]{64}$/.test(s)
export function sameTarget(a:Target,b:Target){return a.kind===b.kind&&a.workId===b.workId&&(a.kind==='variant'&&b.kind==='variant'?a.nodeId===b.nodeId&&a.variantId===b.variantId:a.kind!=='variant'&&b.kind!=='variant'&&a.documentId===b.documentId)}
export function checkedPreview(p:Preview,authenticated:boolean){
 const s=p?.summary
 if(!uuid(p?.token)||!s||!sha(s.sha256)||!uuid(s.projectId)||s.readOnly!==true||s.sourceAuthenticated!==authenticated||!s.target||!uuid(s.target.workId)||!['novel','screenplay','variant','assembly'].includes(s.target.kind)||(s.target.kind==='variant'?(!uuid(s.target.nodeId)||!uuid(s.target.variantId)):!uuid(s.target.documentId))||!Array.isArray(s.versions)||!s.versions.length||s.versions.length>256)throw Error('HISTORY_PACK_INVALID')
 for(const n of [s.sourceBytes,s.uniqueBytes,s.jsonBytes,s.packageBytes,s.evidenceRows])if(!Number.isSafeInteger(n)||n<0)throw Error('HISTORY_PACK_INVALID')
 if(s.jsonBytes>64*1024*1024||s.packageBytes>32*1024*1024||s.evidenceRows>8192||s.sourceBytes>128*1024*1024||s.uniqueBytes>64*1024*1024||s.packageBytes<49||s.jsonBytes<1||s.sourceBytes<s.uniqueBytes)throw Error('HISTORY_PACK_INVALID')
 if(s.limitations!==undefined&&(!Array.isArray(s.limitations)||s.limitations.length>64||s.limitations.some(s=>typeof s!=='string'||s.length>4096)))throw Error('HISTORY_PACK_INVALID')
 if(s.versions.reduce((n,v)=>n+v.units.length,0)>20_000)throw Error('HISTORY_PACK_INVALID')
 const ids=new Map(s.versions.map(v=>[v.id,v]));let count=0
 if(ids.size!==s.versions.length)throw Error('HISTORY_PACK_INVALID')
 for(const v of s.versions){if(!uuid(v.id)||!Number.isSafeInteger(v.number)||v.number<1||!sha(v.snapshotHash)||!sha(v.rowHash)||typeof v.selected!=='boolean'||!Array.isArray(v.units)||v.units.length>20_000||new Set(v.units.map(u=>u.id)).size!==v.units.length||v.units.some(u=>!unitKey(u.id,s.target.kind)||!sha(u.textHash)||typeof u.title!=='string')||(v.selected&&!v.units.length&&s.target.kind!=='assembly'))throw Error('HISTORY_PACK_INVALID');if(s.target.kind==='assembly'&&v.selected){const a=v.arrangement;if(!a||v.units.length||a.projectId!==s.projectId||a.workId!==s.target.workId||a.documentId!==s.target.documentId||a.revision!==v.number||typeof a.title!=='string'||!Array.isArray(a.placements)||a.placements.length>20_000||a.placements.some(p=>![p.linkId,p.nodeId,p.variantId,p.sourceItemId,p.bodyItemId].every(uuid)||(p.titleItemId!==null&&!uuid(p.titleItemId))))throw Error('HISTORY_PACK_INVALID')}else if(v.arrangement!==undefined)throw Error('HISTORY_PACK_INVALID');if(v.selected)count++;if(v.parent!==null&&(!uuid(v.parent)||!ids.has(v.parent)||ids.get(v.parent)!.number>=v.number))throw Error('HISTORY_PACK_INVALID')}
 if(count<1||count>64)throw Error('HISTORY_PACK_INVALID')
 return p
}
export function checkedText(page:TextPage,start:number,unit:Unit){validPage(page,start);if(page.sha256!==unit.textHash)throw Error('HISTORY_PACK_STALE');return page}
