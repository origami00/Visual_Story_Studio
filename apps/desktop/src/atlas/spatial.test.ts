import { describe, expect, it } from 'vitest'
import { analyzePair } from './spatial'
import type { Feature,FeatureType } from './api'
import type { Vertex } from '../maps/api'

function shape(id:string,featureType:FeatureType,vertices:Vertex[],atlasId='map'){
  return {id,featureType,vertices,atlasId,archived:false} satisfies Pick<Feature,'id'|'featureType'|'vertices'|'atlasId'|'archived'>
}
describe('fixed-frame spatial analysis',()=>{
  it('locates a river/road crossing without claiming that the endpoints connect',()=>{
    const river=shape('r','river',[[0,.5],[1,.5]])
    const road=shape('d','road',[[.5,0],[.5,1]])
    const result=analyzePair(river,road,200,100)!
    expect(result.relation).toBe('cross')
    expect(result.contacts).toEqual([{kind:'cross',point:[.5,.5]}])
    expect(result.nearest.distance).toBe(0)
    expect(result.ends.map(x=>x.gap.distance)).toEqual([100,100,50,50])
  })
  it('measures nearby endpoints against the other polyline in anisotropic image pixels',()=>{
    const river=shape('r','river',[[.1,.2],[.5,.3]])
    const coast=shape('c','shoreline',[[.5,.32],[.7,.32]])
    const result=analyzePair(river,coast,1000,100)!
    expect(result.relation).toBe('apart')
    expect(result.nearest.distance).toBeCloseTo(2)
    expect(result.nearest.to).toEqual([.5,.32])
  })
  it('finds the nearest location in an edge interior with the non-square pixel metric',()=>{
    const border=shape('b','boundary',[[0,0],[1,1]])
    const road=shape('d','road',[[.9,.1],[1,.1]])
    const result=analyzePair(road,border,200,100)!
    expect(result.nearest.to[0]).toBeCloseTo(.74)
    expect(result.nearest.to[1]).toBeCloseTo(.74)
    expect(result.nearest.distance).toBeCloseTo(Math.hypot(32,64))
  })
  it('distinguishes areas containing routes, coincident boundaries and shared endpoints',()=>{
    const area=shape('a','terrain',[[0,0],[1,0],[1,1],[0,1]])
    const inside=shape('d','road',[[.2,.4],[.9,.7]])
    expect(analyzePair(area,inside,100,100)?.relation).toBe('contains')
    expect(analyzePair(inside,area,100,100)?.relation).toBe('within')
    const coast=shape('c','shoreline',[[0,.2],[0,.8]])
    expect(analyzePair(area,coast,100,100)?.contacts).toContainEqual({kind:'overlap',point:[0,.5]})
    const next=shape('n','river',[[0,.8],[.1,1]])
    expect(analyzePair(coast,next,100,100)?.relation).toBe('touch')
    expect(analyzePair(coast,next,100,100)?.ends[1].gap.distance).toBe(0)
  })
  it('skips different frames, archived objects, identical identities, and unknown image size',()=>{
    const river=shape('r','river',[[0,0],[1,1]])
    const coast=shape('c','shoreline',[[0,1],[1,0]])
    for(const foreign of [river,{...coast,archived:true},{...coast,atlasId:'other'}]){
      expect(analyzePair(river,foreign,100,50)).toBeUndefined()
    }
    expect(analyzePair(river,coast,0,0)).toBeUndefined()
  })
})
