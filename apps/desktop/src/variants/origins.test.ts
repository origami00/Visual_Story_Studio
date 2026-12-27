import {describe,it,expect} from 'vitest'
import {buildLineage} from './lineage'
import {checkedOrigin,originCandidates,originRequest,type OriginInspection} from './origins'
import type {Catalog,Variant} from './native'
const variant=(id:string):Variant=>({id,nodeId:'node',projectId:'project',workId:'work',name:id,revision:3,nodeRevision:1,blockId:`block-${id}`,blockRevision:3,ownerVariantId:id,isPrimary:false,reference:false,text:`later ${id}`})
function fixture(){const catalog:Catalog={nodes:[{id:'node',title:'合成章节',revision:1,variants:['a','b','c','d','other'].map(variant)}],relations:[['a','b','derived_from'],['b','c','copied_from'],['c','d','translated_from'],['a','other','derived_from']].map(([sourceVariantId,targetVariantId,relationType])=>({sourceVariantId,targetVariantId,relationType}))};return buildLineage(catalog,'project','work','node','d')}
const request=()=>originRequest(fixture(),'a','b','derived_from')
function verified():OriginInspection{return {status:'verified',proof:{source:{id:'source-history',number:2,kind:'manual',snapshot:{...variant('a'),revision:2,blockRevision:2,text:'exact 🌊\r\n👩‍👩‍👧'}},current:variant('d'),derivedVariantId:'b',derivedName:'b',relationType:'derived_from',commandId:'command',sourceSnapshotHash:'a'.repeat(64),sourceTextHash:'b'.repeat(64),initialHistoryId:'initial-history',currentHistoryId:'current-history'}}}
describe('exact derivation origin selection',()=>{
 it('selects the actual ancestral edge rather than an off-path fork or a later current body',()=>{
   const lineage=fixture();expect(originCandidates(lineage,'a').map(r=>r.targetVariantId)).toEqual(['b'])
   expect(()=>originRequest(lineage,'a','other','derived_from')).toThrow()
   const result=checkedOrigin(verified(),request(),'node');expect(result.status).toBe('verified')
   if(result.status==='verified')expect(result.proof.source.snapshot.text).toBe('exact 🌊\r\n👩‍👩‍👧')
 })
 it('keeps multiple proven candidate edges explicit instead of guessing which fork',()=>{
   const lineage=fixture();lineage.relations.push({sourceVariantId:'a',targetVariantId:'c',relationType:'copied_from'})
   expect(originCandidates(lineage,'a').map(r=>r.targetVariantId)).toEqual(['b','c'])
   expect(originRequest(lineage,'a','c','copied_from').derivedVariantId).toBe('c')
 })
 it('does not call reference, alternative, descendant or missing endpoints precise ancestors',()=>{
   const lineage=fixture();lineage.relations.push({sourceVariantId:'a',targetVariantId:'d',relationType:'references'},{sourceVariantId:'a',targetVariantId:'d',relationType:'alternative_to'})
   expect(originCandidates(lineage,'a')).toHaveLength(1);expect(originCandidates(lineage,'d')).toEqual([]);expect(originCandidates(lineage,'absent')).toEqual([])
 })
 it.each(['project','source-node','source-id','current-id','current-revision','current-block','edge','digest','history'])('rejects a mismatched %s result',mode=>{
   const result=verified();if(result.status!=='verified')throw Error()
   const p=result.proof
   if(mode==='project')p.source.snapshot.projectId='foreign'
   if(mode==='source-node')p.source.snapshot.nodeId='other-node'
   if(mode==='source-id')p.source.snapshot.id='other'
   if(mode==='current-id')p.current.id='b'
   if(mode==='current-revision')p.current.revision++
   if(mode==='current-block')p.current.blockRevision++
   if(mode==='edge')p.derivedVariantId='c'
   if(mode==='digest')p.sourceSnapshotHash='no digest'
   if(mode==='history')p.source.number=0
   expect(()=>checkedOrigin(result,request(),'node')).toThrow()
 })
 it.each(['missingEvidence','invalidEvidence','budgetExceeded'] as const)('retains %s as unavailable without substituting current source text',reason=>{
   expect(checkedOrigin({status:'unavailable',reason},request(),'node')).toEqual({status:'unavailable',reason})
 })
 it('rejects unknown or partial evidence formats',()=>expect(()=>checkedOrigin({status:'future'} as unknown as OriginInspection,request(),'node')).toThrow())
})
