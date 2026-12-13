import {describe,expect,it} from 'vitest'
import {newShot,schedule} from './model'
import {cursorAt,parseReviewTime,playableEnd,reviewPins} from './review'

describe('saved shot review plans',()=>{
  it('cuts exactly at the saved millisecond and stops global timing at the first unknown duration',()=>{
    const rows=schedule([1250,337,null,1200].map(durationMs=>({...newShot(),durationMs})))
    expect(playableEnd(rows)).toBe(1587n)
    expect(cursorAt(rows,1249n)).toEqual({index:0,offset:1249n})
    expect(cursorAt(rows,1250n)).toEqual({index:1,offset:0n})
    expect(cursorAt(rows,1587n)).toEqual({index:1,offset:337n})
    expect(rows[3].start).toBeNull()
    expect(parseReviewTime('18:01:13.007')).toBe(64873007n)
    expect(parseReviewTime('00:01:07.0077')).toBeUndefined()
  })

  it('never substitutes current media or another asset for a saved pin',()=>{
    const assetId='asset', versionId='original'
    const shot={...newShot(),pins:[{assetId,versionId,usageRole:'分镜原画'}]}
    const current={assetId,versionId:'new',title:'原图',version:2,mimeType:'image/png',availability:'available'}
    expect(reviewPins(shot,[current,{...current,assetId:'other',versionId}])[0].version).toBeUndefined()
    expect(reviewPins(shot,[current,{...current,versionId,version:1,availability:'missing'}])[0])
      .toMatchObject({kind:'image',version:{version:1,availability:'missing'}})
  })
})
