import { invoke } from '@tauri-apps/api/core'
import type { Work } from '../native'
import type { Variant } from '../variants/native'
export type MergeTarget=
 |{kind:'novel';workId:string;documentId:string;chapterId:string;expectedRevision:number}
 |{kind:'variant';workId:string;nodeId:string;variantId:string;expectedRevision:number;expectedBlockRevision:number;copyOnWrite:boolean}
export type MergeSource={kind:'novel';documentId:string;chapterId:string;historyId:string}|{kind:'variant';variantId:string;historyId:string}
export interface Selection{projectId:string;target:MergeTarget;base:MergeSource;incoming:MergeSource}
export type Segment={kind:'text';text:string;source:string}|{kind:'conflict';id:string;base:string;left:string;right:string;startUtf16:number;endUtf16:number}
export interface Choice{id:string;pick:'base'|'left'|'right'|'custom';text:string|null}
export interface Info{label:string;sha256:string;bytes:number;utf16Units:number;number:number|null}
export interface Plan{schema:'vss.three-way-plan.v1';selection:Selection;current:Info;base:Info;incoming:Info;merge:{segments:Segment[];coarse:boolean;conflicts:number};lineageNote:string;planHash:string}
export interface ReviewRequest{selection:Selection;planHash:string;choices:Choice[];confirmedLineage:boolean}
export interface Review{planHash:string;resultHash:string;reviewHash:string;text:string;bytes:number;utf16Units:number}
export interface CommitRequest{review:ReviewRequest;reviewHash:string;commandId:string;confirmedPreview:boolean}
export type Outcome={kind:'novel';work:Work;chapterId:string}|{kind:'variant';variant:Variant}
export interface SourcePage{options:{reference:MergeSource;label:string;number:number}[];variants:{id:string;name:string}[];nextBefore:number|null}
export interface SourceRequest{projectId:string;target:MergeTarget;sourceVariantId:string|null;beforeNumber:number|null}
export interface MergeHost{review(request:ReviewRequest):Promise<Review>;commit(request:CommitRequest):Promise<Outcome>;current(projectId:string,target:MergeTarget):Promise<Outcome>}
export const mergeNative={
 sources:(request:SourceRequest)=>invoke<SourcePage>('merge_sources',{request}),
 preview:(request:Selection)=>invoke<Plan>('merge_preview',{request}),
 review:(request:ReviewRequest)=>invoke<Review>('merge_review',{request}),
 commit:(request:CommitRequest)=>invoke<Outcome>('merge_commit',{request}),
 current:(projectId:string,target:MergeTarget)=>invoke<Outcome>('merge_current',{projectId,target}),
}
