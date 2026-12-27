import {describe,expect,it} from 'vitest'
import {delivery,durationText,fromSource,issues,newShot,parseDuration,schedule,timecode,type ShotGraph} from './model'

describe('shot schedule and production delivery',()=>{
  it('preserves millisecond precision and distinguishes missing time from an invalid value',()=>{
    for(const ms of [1,3456,30000,Number.MAX_SAFE_INTEGER])expect(parseDuration(durationText(ms))).toBe(ms)
    expect(parseDuration('')).toBe(null)
    for(const value of ['0','-1','2.0009','2e3','9007199254741'])expect(parseDuration(value)).toBeUndefined()
  })
  it('carries unknown starts through later shots and retains multi-line dialogue in the delivery sheet',()=>{
    const a=newShot(),b={...newShot(),durationMs:3500}
    b.brief.dialogue='山谷。\n回声。'
    const g:ShotGraph={revision:3,workTitle:'山行',shots:[a,b],assets:[],sources:[],nodes:[]}
    expect(schedule(g.shots).map(r=>r.start)).toEqual([0n,null])
    expect(delivery(g)).toContain('山谷。\n回声。')
    a.durationMs=2150
    expect(timecode(schedule(g.shots)[1].end)).toBe('00:00:05.650')
  })
  it('copies a stable source frame and only starts production with a duration and visual brief',()=>{
    const source={active:true,boardId:'b',boardTitle:'雪路',boardType:'storyboard' as const,boardRevision:1,itemId:'i',title:'脚印',description:'雪',nodeId:'n',assetId:'a',versionId:'v1',fingerprint:'0'.repeat(64)}
    const asset={assetId:'a',versionId:'v1',title:'图',version:1,mimeType:'image/png',availability:'available'}
    const s=fromSource(source,[asset])
    expect(s.pins[0].versionId).toBe('v1');expect(s.brief.visual).toBe('雪')
    s.productionStatus='planned';expect(issues(s,null)).toHaveLength(1);expect(issues(s,3200)).toEqual([])
    expect(fromSource(source,[{...asset,availability:'missing'}]).pins).toEqual([])
  })
})
