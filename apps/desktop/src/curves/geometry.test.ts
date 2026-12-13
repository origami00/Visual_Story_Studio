import { expect,it } from 'vitest'
import { curveGeometry,curveNumber } from './geometry'
import type { CurveAnalysis,CurveSample } from './curveApi'
const sample=(id:string,value:number|null,trusted=true):CurveSample=>({nodeId:id,title:id,order:0,trusted,candidateTrusted:false,reason:null,
  point:value==null?null:{id,seriesId:'s',nodeId:id,value,weight:1,sourceType:'manual',locked:false,annotation:'',isTurningPoint:false,revision:1,derivedValue:null,provenance:null}})
const analysis=(samples:CurveSample[])=>({samples} as CurveAnalysis)

it('keeps missing and stale values as gaps instead of zero-filling or connecting across them',()=>{
  const geometry=curveGeometry(analysis([sample('a',2),sample('missing',null),sample('stale',5,false),sample('b',8)]),0,10)
  expect(geometry.segments.map(segment=>segment.map(p=>p.id))).toEqual([['a'],['b']])
  expect(geometry.points.filter(Boolean)).toHaveLength(2)
  expect(geometry.points[0]?.x).toBe(55);expect(geometry.points[3]?.x).toBe(645)
})
it('handles one sample, extreme finite scales and subnormal scales without invalid coordinates',()=>{
  for(const [min,max,value] of [[-1e308,1e308,0],[5e-324,1e-323,5e-324],[0,10,6]]) {
    const point=curveGeometry(analysis([sample('a',value)]),min,max).points[0]!
    expect(point.x).toBe(350);expect(Number.isFinite(point.y)).toBe(true);expect(point.y).toBeGreaterThanOrEqual(30);expect(point.y).toBeLessThanOrEqual(235)
  }
})
it('rejects corrupt scale or out-of-range data and keeps authored markers',()=>{
  expect(()=>curveGeometry(analysis([sample('bad',11)]),0,10)).toThrow()
  expect(()=>curveGeometry(analysis([]),2,2)).toThrow()
  const s=sample('a',5);s.point!.locked=true;s.point!.isTurningPoint=true
  expect(curveGeometry(analysis([s]),0,10).points[0]).toMatchObject({locked:true,turning:true,value:5})
  expect(curveNumber(null)).toBe('—');expect(curveNumber(0)).toBe('0');expect(curveNumber(1e308).length).toBeLessThan(20)
  expect(curveNumber(5e-324)).not.toBe('0')
})
