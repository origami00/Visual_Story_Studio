import { expect,it } from 'vitest'
import { DraftQueue } from './draftQueue'
it('serializes stages and clears only after dispatched native writes finish',async()=>{
 const queue=new DraftQueue();const order:string[]=[];let release!:()=>void
 const gate=new Promise<void>(done=>release=done)
 const first=queue.stage(async()=>{order.push('stage-start');await gate;order.push('stage-finish')})
 await Promise.resolve();await Promise.resolve()
 const second=queue.stage(async()=>{order.push('should-skip')})
 const closed=queue.release(async()=>{order.push('clear')})
 release();await first;expect(await second).toBe(false);await closed
 expect(order).toEqual(['stage-start','stage-finish','clear']);expect(await queue.stage(async()=>{throw Error('closed')})).toBe(false)
})
it('does not poison a newer stage after failure and reopens when clearing fails',async()=>{
 const queue=new DraftQueue();await expect(queue.stage(async()=>{throw Error('disk')})).rejects.toThrow('disk')
 expect(await queue.stage(async()=>{})).toBe(true)
 await expect(queue.release(async()=>{throw Error('clear failed')})).rejects.toThrow('clear failed')
 expect(queue.closed).toBe(false);expect(await queue.stage(async()=>{})).toBe(true)
})
it('drops a queued stage when its acknowledged baseline is no longer current',async()=>{
 const queue=new DraftQueue();let baseline=1
 const stale=queue.stage(async()=>{throw Error('must not write stale baseline')},()=>baseline===1)
 baseline=2;expect(await stale).toBe(false)
})
