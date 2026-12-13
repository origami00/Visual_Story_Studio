import { describe, expect, it } from 'vitest'
import { lineOffsets, resumePosition } from './transfer'

const target={workId:'work',documentId:'document',chapterId:'chapter'}
const mark={id:'chapter',paragraph:1,mode:'continuous' as const,fraction:.3587}

describe('one-time independent chapter reading state',()=>{
  it('maps visible paragraph indexes into UTF-16 without splitting surrogate pairs or losing empty lines',()=>{
    const text='🌊\n\n港口\n'
    expect(lineOffsets(text,-1)).toEqual([0,0])
    expect(lineOffsets(text,0)).toEqual([0,2])
    expect(lineOffsets(text,1)).toEqual([3,3])
    expect(lineOffsets(text,2)).toEqual([4,6])
    expect(lineOffsets(text,3)).toEqual([7,7])
    expect(lineOffsets(text,4)).toBeUndefined()
  })
  it('binds normalized text including mixed line endings and sends no body',async()=>{
    const a=await resumePosition(target,'🌊\r\n渡口\r',mark)
    expect(a).toEqual(await resumePosition(target,'🌊\n渡口\n',mark))
    expect(a).toEqual({textSha256:expect.stringMatching(/^[0-9a-f]{64}$/),paragraph:1,permille:359})
    expect(a.textSha256).not.toBe((await resumePosition(target,'🌊\n渡口',mark)).textSha256)
  })
  it('rejects stale or malformed reader coordinates',async()=>{
    for(const delta of [{id:'wrong'},{fraction:NaN},{fraction:-1},{fraction:1.1},{paragraph:5},{paragraph:-2},{paragraph:1.5}]){
      await expect(resumePosition(target,'a\nb',{...mark,...delta})).rejects.toThrow()
    }
  })
})
