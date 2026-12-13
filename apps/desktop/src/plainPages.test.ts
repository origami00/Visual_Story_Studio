import {describe,expect,it} from 'vitest'
import {plainBoundaries} from './plainPages'

describe('originals retained when the history viewer is unavailable',()=>{
  it('represents an empty manuscript and a full page without phantom pages',()=>{
    expect(plainBoundaries('')).toEqual([0,0])
    expect(plainBoundaries('灯'.repeat(4096))).toEqual([0,4096])
  })
  it('keeps newlines and supplementary characters intact at consecutive edges',()=>{
    const body='港'.repeat(4095)+'🌌'+'x'.repeat(4093)+'\r\n'+'晨'
    const ends=plainBoundaries(body)
    expect(ends).toEqual([0,4095,8190,8193])
    expect(ends.slice(1).map((e,i)=>body.slice(ends[i],e)).join('')).toBe(body)
  })
  it('can page a long original without recursion or data loss',()=>{
    const text='.\r\n夜🌌'.repeat(400000)
    const ends=plainBoundaries(text)
    const parts=ends.slice(1).map((end,i)=>text.slice(ends[i],end))
    expect(parts.every(p=>p.length<=4096&&!/[\ud800-\udbff\r]$/.test(p))).toBe(true)
    expect(parts.join('')).toBe(text)
  })
})
