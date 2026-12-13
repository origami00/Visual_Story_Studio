import {invoke} from '@tauri-apps/api/core'
import type {Variant,Version} from './native'
import type {Lineage} from './lineage'
export interface OriginRequest {projectId:string;workId:string;nodeId:string;currentVariantId:string;expectedRevision:number;expectedBlockRevision:number;sourceVariantId:string;derivedVariantId:string;relationType:string}
export interface OriginProof {source:Version;current:Variant;derivedVariantId:string;derivedName:string;relationType:string;commandId:string;sourceSnapshotHash:string;sourceTextHash:string;initialHistoryId:string;currentHistoryId:string}
export type OriginInspection={status:'verified';proof:OriginProof}|{status:'unavailable';reason:'missingEvidence'|'invalidEvidence'|'budgetExceeded'}
export const originNative={read:(request:OriginRequest)=>invoke<OriginInspection>('variant_origin',{request})}
const kinds=new Set(['derived_from','copied_from','translated_from'])
export function originCandidates(lineage:Lineage,sourceId:string){
  if(!lineage.ancestors.some(v=>v.id===sourceId&&v.variant))return []
  const towardsCurrent=new Set([lineage.current.id,...lineage.ancestors.map(v=>v.id)])
  return lineage.relations.filter(r=>r.sourceVariantId===sourceId&&towardsCurrent.has(r.targetVariantId)&&kinds.has(r.relationType)&&lineage.entries.get(r.targetVariantId)?.variant)
}
export function originRequest(lineage:Lineage,sourceId:string,derivedId:string,relationType:string):OriginRequest{
  if(!originCandidates(lineage,sourceId).some(r=>r.targetVariantId===derivedId&&r.relationType===relationType))throw Error('精确来源不属于当前谱系。')
  const v=lineage.current.variant
  return {projectId:v.projectId,workId:v.workId,nodeId:v.nodeId,currentVariantId:v.id,expectedRevision:v.revision,expectedBlockRevision:v.blockRevision,sourceVariantId:sourceId,derivedVariantId:derivedId,relationType}
}
export function checkedOrigin(result:OriginInspection,request:OriginRequest,sourceNodeId:string):OriginInspection{
  if(result?.status==='unavailable'&&['missingEvidence','invalidEvidence','budgetExceeded'].includes(result.reason))return result
  if(result?.status!=='verified')throw Error('精确来源返回无效。')
  const p=result.proof,s=p?.source?.snapshot,c=p?.current,hash=(s:unknown)=>typeof s==='string'&&/^[0-9a-f]{64}$/.test(s),positive=(n:number)=>Number.isSafeInteger(n)&&n>0
  if(!s||!c||s.id!==request.sourceVariantId||s.nodeId!==sourceNodeId||s.projectId!==request.projectId||s.workId!==request.workId||
    c.id!==request.currentVariantId||c.projectId!==request.projectId||c.workId!==request.workId||c.nodeId!==request.nodeId||c.revision!==request.expectedRevision||c.blockRevision!==request.expectedBlockRevision||
    p.derivedVariantId!==request.derivedVariantId||p.relationType!==request.relationType||!p.commandId||!p.initialHistoryId||!p.currentHistoryId||!p.source.id||
    !positive(p.source.number)||!positive(s.revision)||!positive(s.blockRevision)||typeof s.text!=='string'||typeof c.text!=='string'||!hash(p.sourceSnapshotHash)||!hash(p.sourceTextHash))throw Error('精确来源身份或修订不匹配。')
  return result
}
