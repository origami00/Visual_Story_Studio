import {beforeEach,describe,expect,it,vi} from 'vitest'
import type {Catalog,Variant} from '../variants/native'
import type {ScriptSnapshot} from '../screenplay/session'
import {resolveNodeWriting,type NodeWritingTarget} from './nodeWriting'
const host=vi.hoisted(()=>({list:vi.fn(),script:vi.fn()}))
vi.mock('../variants/native',()=>({variantNative:{list:host.list}}))
vi.mock('../screenplay/native',()=>({openScreenplay:host.script}))
const variant:Variant={id:'v',nodeId:'n',workId:'w',projectId:'p',name:'same',revision:3,nodeRevision:7,isPrimary:false,text:'retained',reference:false,blockId:'b',blockRevision:2,ownerVariantId:'v'}
const catalog:Catalog={nodes:[{id:'other',title:'same',revision:7,variants:[{...variant,id:'other-v',nodeId:'other',isPrimary:true}]},{id:'n',title:'same',revision:7,variants:[variant],screenplays:[{documentId:'d',variantId:'script-v',sourceVariantId:'v',title:'same',revision:2}]}],relations:[]}
const target:NodeWritingTarget={kind:'variant',nodeId:'n',nodeRevision:7,variantId:'v',revision:3}
const script:NodeWritingTarget={kind:'screenplay',nodeId:'n',nodeRevision:7,variantId:'script-v',documentId:'d',sourceVariantId:'v',revision:2}
const snapshot:ScriptSnapshot={kind:'screenplay',projectId:'p',workId:'w',documentId:'d',title:'same',revision:2,lines:[]}
beforeEach(()=>{host.list.mockReset().mockResolvedValue(structuredClone(catalog));host.script.mockReset().mockResolvedValue(snapshot)})
describe('native node writing navigation identity',()=>{
 it('keeps the exact non-primary variant among same-title nodes',async()=>{expect(await resolveNodeWriting('p','w',target)).toEqual({kind:'variant',catalog,variantId:'v'});expect(host.script).not.toHaveBeenCalled()})
 it.each(['node','variant','project','work','missing','duplicate'])('refuses %s drift before opening a variant',async kind=>{const c=structuredClone(catalog),n=c.nodes[1];if(kind==='node')n.revision++;if(kind==='variant')n.variants[0].revision++;if(kind==='project')n.variants[0].projectId='foreign';if(kind==='work')n.variants[0].workId='foreign';if(kind==='missing')n.variants=[];if(kind==='duplicate')c.nodes.push(n);host.list.mockResolvedValue(c);await expect(resolveNodeWriting('p','w',target)).rejects.toThrow('已经变化');expect(host.script).not.toHaveBeenCalled()})
 it('opens the exact script and rechecks the owning catalog after reading it',async()=>{expect(await resolveNodeWriting('p','w',script)).toEqual({kind:'screenplay',snapshot});expect(host.script).toHaveBeenCalledWith('p','d');expect(host.list).toHaveBeenCalledTimes(2)})
 it.each(['projectId','workId','documentId','revision'])('rejects a mismatched script %s',async key=>{host.script.mockResolvedValue({...snapshot,[key]:key==='revision'?4:'foreign'});await expect(resolveNodeWriting('p','w',script)).rejects.toThrow('已经变化')})
 it('rejects ownership changed between native catalog and script reads',async()=>{const changed=structuredClone(catalog);changed.nodes[1].screenplays![0].sourceVariantId='foreign';host.list.mockResolvedValueOnce(catalog).mockResolvedValueOnce(changed);await expect(resolveNodeWriting('p','w',script)).rejects.toThrow('已经变化')})
})
