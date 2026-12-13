import { invoke } from '@tauri-apps/api/core'
import type { Project } from './native'
import type { ScriptElement } from './screenplay'
export type CreativeBody=
 |{kind:'screenplay';workId:string;documentId:string;expectedRevision:number;lines:readonly ScriptElement[]}
 |{kind:'variant';workId:string;nodeId:string;variantId:string;expectedRevision:number;expectedBlockRevision:number;text:string;copyOnWrite:boolean}
export interface CreativeDraft{id:string;hash:string;entityType:'document'|'content_variant';targetId:string;baseRevision:number;title:string;body:CreativeBody;createdAt:number;canRestore:boolean;canDiscard:boolean}
export interface ResolveCreative{projectId:string;checkpointId:string;hash:string;entityType:CreativeDraft['entityType'];targetId:string;baseRevision:number;mode:'restore'|'discard';commandId:string}
export const creativeNative={
  stage:(projectId:string,body:CreativeBody,commandId:string)=>invoke<void>('stage_creative_draft',{request:{projectId,body,commandId}}),
  list:(projectId:string)=>invoke<CreativeDraft[]>('list_creative_drafts',{projectId}),
  resolve:(request:ResolveCreative)=>invoke<Project>('resolve_creative_draft',{request}),
  async clear(projectId:string,entityType:CreativeDraft['entityType'],targetId:string,baseRevision:number){
    const drafts=await this.list(projectId)
    for(const draft of drafts.filter(d=>d.entityType===entityType&&d.targetId===targetId&&d.baseRevision===baseRevision)){
      if(!draft.canDiscard)throw Error('RECOVERY_PENDING')
      await this.resolve({projectId,checkpointId:draft.id,hash:draft.hash,entityType,targetId,baseRevision,mode:'discard',commandId:crypto.randomUUID()})
    }
  },
}
