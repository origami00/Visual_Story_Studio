import {describe,it,expect} from 'vitest'
import {ancestorForCompare,buildLineage,LINEAGE_LIMITS} from './lineage'
import type {Catalog,Variant} from './native'
const variant=(id:string,nodeId='node'):Variant=>({id,nodeId,projectId:'project',workId:'work',name:id,text:`saved ${id}\r\n🌊`,revision:2,blockRevision:3,nodeRevision:1,blockId:`block-${id}`,ownerVariantId:id,isPrimary:false,reference:false})
function fixture():Catalog{return {nodes:[{id:'node',title:'起点',revision:1,variants:['a','b','c','d','reference','parallel'].map(id=>variant(id))},{id:'other',title:'终点',revision:1,variants:[variant('e','other')]}],relations:[['a','b','derived_from'],['b','c','copied_from'],['c','d','translated_from'],['d','e','derived_from'],['reference','d','references'],['parallel','d','alternative_to']].map(([sourceVariantId,targetVariantId,relationType])=>({sourceVariantId,targetVariantId,relationType}))}}
const build=(catalog=fixture(),id='d',node='node')=>buildLineage(catalog,'project','work',node,id)
describe('saved variant lineage',()=>{
  it('browses multiple levels and cross-node descendants without treating references or alternatives as ancestors',()=>{
    const result=build();expect(result.current.id).toBe('d')
    expect(result.ancestors.map(e=>[e.id,e.depth])).toEqual([['c',1],['b',2],['a',3]])
    expect(result.descendants.map(e=>[e.id,e.nodeTitle])).toEqual([['e','终点']])
    expect(ancestorForCompare(result,'a').text).toBe('saved a\r\n🌊')
    expect(()=>ancestorForCompare(result,'reference')).toThrow()
    expect(()=>ancestorForCompare(result,'e')).toThrow()
  })
  it('reads the supplied saved revision and does not mutate a frozen catalog or infer a historical source baseline',()=>{
    const catalog=fixture();catalog.nodes[0].variants[0]={...variant('a'),revision:9,text:'later saved ancestor'}
    const before=JSON.stringify(catalog);const result=build(catalog)
    expect(ancestorForCompare(result,'a').text).toBe('later saved ancestor');expect(JSON.stringify(catalog)).toBe(before)
  })
  it('shows retained and screenplay endpoints without supplying fabricated prose',()=>{
    const catalog=fixture();catalog.nodes[0].screenplays=[{documentId:'script-doc',variantId:'script',sourceVariantId:'gone',title:'改编',revision:1}]
    catalog.relations.push({sourceVariantId:'gone',targetVariantId:'a',relationType:'derived_from'},{sourceVariantId:'script',targetVariantId:'d',relationType:'copied_from'})
    const result=build(catalog);expect(result.ancestors.find(e=>e.id==='gone')?.kind).toBe('unavailable');expect(result.ancestors.find(e=>e.id==='script')?.kind).toBe('screenplay')
    expect(()=>ancestorForCompare(result,'gone')).toThrow();expect(()=>ancestorForCompare(result,'script')).toThrow()
  })
  it.each(['scope','node','duplicate','cycle','unknown','duplicate-edge','revision','missing-current'])('rejects invalid %s without using a partial graph',mode=>{
    const catalog=fixture()
    if(mode==='scope')catalog.nodes[0].variants[0].workId='other-work'
    if(mode==='node')catalog.nodes[0].variants[0].nodeId='other'
    if(mode==='duplicate')catalog.nodes[0].variants.push(variant('a'))
    if(mode==='cycle')catalog.relations.push({sourceVariantId:'d',targetVariantId:'a',relationType:'derived_from'})
    if(mode==='unknown')catalog.relations[0].relationType='unknown'
    if(mode==='duplicate-edge')catalog.relations.push(catalog.relations[0])
    if(mode==='revision')catalog.nodes[0].variants[0].blockRevision=0
    if(mode==='missing-current')catalog.nodes[0].variants=catalog.nodes[0].variants.filter(v=>v.id!=='d')
    expect(()=>build(catalog)).toThrow()
  })
  it('rejects a moved current variant even when its ID is known',()=>expect(()=>build(fixture(),'e','node')).toThrow())
  it('fails closed on graph and visible traversal budgets',()=>{
    const tooMany=fixture();tooMany.nodes[0].variants=Array.from({length:LINEAGE_LIMITS.variants+1},(_,i)=>variant(String(i)));expect(()=>build(tooMany)).toThrow()
    const catalog=fixture();catalog.relations=Array.from({length:LINEAGE_LIMITS.relations+1},()=>catalog.relations[0]);expect(()=>build(catalog)).toThrow()
    const chain:Catalog={nodes:[{id:'node',title:'合成链',revision:1,variants:Array.from({length:258},(_,i)=>variant(String(i)))}],relations:Array.from({length:257},(_,i)=>({sourceVariantId:String(i),targetVariantId:String(i+1),relationType:'derived_from'}))}
    expect(()=>build(chain,'257')).toThrow(/预算/)
  })
  it('accepts converging ancestry without duplicate rows and detects cycles through unreadable endpoints',()=>{
    const catalog=fixture();catalog.relations.push({sourceVariantId:'a',targetVariantId:'d',relationType:'derived_from'})
    expect(build(catalog).ancestors.filter(e=>e.id==='a')).toHaveLength(1)
    catalog.relations.push({sourceVariantId:'x',targetVariantId:'y',relationType:'derived_from'},{sourceVariantId:'y',targetVariantId:'x',relationType:'derived_from'})
    expect(()=>build(catalog)).toThrow()
  })
})
