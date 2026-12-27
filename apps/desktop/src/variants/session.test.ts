import { expect, it } from 'vitest'
import { VariantSession } from './session'
import type { Edit, Variant, VariantHost } from './native'
const initial:Variant={id:'variant',nodeId:'node',workId:'work',projectId:'project',name:'合成',revision:1,nodeRevision:2,isPrimary:false,text:'原稿',reference:false,blockId:'block',blockRevision:1,ownerVariantId:'variant'}
function saved(request:Edit):Variant {return {...initial,revision:request.expectedRevision+1,blockRevision:request.expectedBlockRevision+1,text:request.text}}
it('restores exact line endings on undo after a full replacement and follows the latest save',async()=>{
 const original={...initial,text:'甲\r\n🌊\r乙\n尾'}
 const host:VariantHost={async save(request){return saved(request)},async check(){return null}}
 const session=new VariantSession(original,host,()=> 'command')
 const scratch=session.edit(original.text,'单行')
 const restored=session.edit(scratch,'甲\n🌊\n乙\n尾')
 expect(restored).toBe(original.text)
 expect(session.dirty(restored)).toBe(false)
 const changed=session.edit(restored,'甲\n🌊\n乙\n终')
 expect(changed).toBe('甲\r\n🌊\r乙\n终')
 expect(session.dirty(changed)).toBe(true)
 await session.save(changed)
 expect(session.edit('', '甲\n🌊\n乙\n终')).toBe(changed)
 expect(session.dirty(session.edit('', '甲\n🌊\n乙\n尾'))).toBe(true)
})
it('retries the exact request after a lost acknowledgement',async()=>{
 const requests:Edit[]=[];let fail=true
 const host:VariantHost={async save(request){requests.push(structuredClone(request));if(fail){fail=false;throw Error('lost')}return saved(request)},async check(){throw Error('unexpected')}}
 let counter=0;const session=new VariantSession(initial,host,()=>`command-${++counter}`)
 await expect(session.save('新稿')).rejects.toThrow('lost');expect(session.pending).toBe(true);expect(session.current).toEqual(initial)
 const result=await session.save('新稿');expect(result.text).toBe('新稿');expect(requests[1]).toEqual(requests[0]);expect(counter).toBe(1);expect(session.pending).toBe(false)
})
it('checks a superseded failed request without reapplying it before saving the new draft',async()=>{
 const savedRequests:Edit[]=[];const checked:Edit[]=[];let fail=true
 const host:VariantHost={async save(request){savedRequests.push(request);if(fail){fail=false;throw Error('lost')}return saved(request)},async check(request){checked.push(request);return null}}
 let counter=0;const session=new VariantSession(initial,host,()=>`command-${++counter}`)
 await expect(session.save('旧的未提交稿')).rejects.toThrow('lost')
 const result=await session.save('后来改稿');expect(result.text).toBe('后来改稿');expect(checked).toEqual([savedRequests[0]])
 expect(savedRequests.map(r=>r.text)).toEqual(['旧的未提交稿','后来改稿']);expect(savedRequests[1].expectedRevision).toBe(1);expect(savedRequests[1].commandId).not.toBe(savedRequests[0].commandId)
})
it('advances only the confirmed baseline when an earlier pending write did commit',async()=>{
 let lost:Edit|undefined;const requests:Edit[]=[]
 const host:VariantHost={async save(request){requests.push(request);if(!lost){lost=request;throw Error('lost')}return saved(request)},async check(request){return saved(request)}}
 let counter=0;const session=new VariantSession(initial,host,()=>`command-${++counter}`)
 await expect(session.save('磁盘已提交稿')).rejects.toThrow('lost')
 await session.save('再改稿');expect(requests[1].expectedRevision).toBe(2);expect(requests[1].expectedBlockRevision).toBe(2);expect(session.current.text).toBe('再改稿')
})
it('keeps the buffer unresolved when scope or revision in the acknowledgement is wrong',async()=>{
 const host:VariantHost={async save(request){return {...saved(request),id:'sibling'}},async check(){throw Error('unavailable')}}
 const session=new VariantSession(initial,host,()=> 'command')
 await expect(session.save('保留稿')).rejects.toThrow('INVALID_RECEIPT');expect(session.current.text).toBe('原稿');expect(session.pending).toBe(true)
 await expect(session.save('继续改稿')).rejects.toThrow('unavailable');expect(session.current.text).toBe('原稿');expect(session.pending).toBe(true)
})
it('requires explicit copy-on-write and verifies its new ownership receipt',async()=>{
 const reference={...initial,reference:true,ownerVariantId:'source'}
 const requests:Edit[]=[]
 const host:VariantHost={async save(request){requests.push(request);return {...saved(request),blockId:'copy',blockRevision:1,reference:false,ownerVariantId:'variant'}},async check(){return null}}
 const session=new VariantSession(reference,host,()=> 'command')
 await expect(session.save('不可直接写引用')).rejects.toThrow('READ_ONLY');expect(requests).toHaveLength(0)
 const result=await session.save('我的副本',true);expect(result.reference).toBe(false);expect(requests[0].copyOnWrite).toBe(true)
})
it('stages before committing, checks a lost commit before staging changed text, and releases drafts',async()=>{
 const order:string[]=[];let lost:Edit|undefined
 const host:VariantHost={async stage(request){order.push('stage:'+request.text)},async clear(){order.push('clear')},async save(request){order.push('save:'+request.text);if(!lost){lost=request;throw Error('lost')}return saved(request)},async check(request){order.push('check:'+request.text);return saved(request)}}
 let number=0;const session=new VariantSession(initial,host,()=>`command-${++number}`)
 await expect(session.save('已提交稿')).rejects.toThrow('lost')
 await session.checkpoint('后来改稿');expect(session.current.revision).toBe(2);expect(order).toEqual(['stage:已提交稿','save:已提交稿','check:已提交稿','stage:后来改稿'])
 await session.releaseDraft();expect(order.at(-1)).toBe('clear');expect(await session.checkpoint('关闭后不可重建')).toBe(false)
})
