import {describe,expect,it} from 'vitest'
import type {Vertex} from '../maps/api'
import type {Feature,FeatureType} from './api'
import {analyzeRivers} from './riverNetwork'

function feature(id:string,vertices:Vertex[],featureType:FeatureType='river'):Feature {
  return {id,vertices,featureType,name:id,atlasId:'synthetic',description:'',
    revision:1,archived:false,loreEntityId:null,generationId:null}
}

describe('directed river groups on the pinned image',()=>{
  it('uses the source pixel aspect ratio, joins a downstream segment and groups a common lake',()=>{
    const rivers=[
      feature('main',[[.5,.1],[.5,.9]]),
      feature('tributary',[[.1,.4],[.498,.4]]),
      feature('other',[[.85,.2],[.65,.9]]),
    ]
    const lake=feature('lake',[[.45,.84],[.7,.84],[.7,.95],[.45,.95]],'lake')
    const size={width:1000,height:100}
    expect(analyzeRivers(rivers,[lake],size,1).links).toHaveLength(0)
    const report=analyzeRivers(rivers,[lake],size,2)
    expect(report.links).toHaveLength(1)
    expect(report.links[0].to.gap).toBeCloseTo(2)
    expect(report.links[0].to.point).toEqual([.5,.4])
    expect(report.outlets.map(({lake,riverIds})=>({lake:lake?.id,riverIds})))
      .toEqual([{lake:'lake',riverIds:['main','tributary','other']}])
    expect(report.outlets[0].lengthPx).toBeCloseTo(80+398+Math.hypot(200,70))
    expect(report).toEqual(analyzeRivers(rivers,[lake],size,2))
  })

  it('preserves ambiguous receiving segments and ignores crossings without endpoints',()=>{
    const rivers=[
      feature('left',[[.4,.1],[.4,.9]]),
      feature('right',[[.6,.1],[.6,.9]]),
      feature('center',[[.5,.2],[.5,.5]]),
      feature('crossing',[[.1,.6],[.9,.6]]),
    ]
    const result=analyzeRivers(rivers,[],{width:100,height:200},10)
    expect(result.links).toHaveLength(0)
    expect(result.ambiguous.map(({from,candidates})=>[from.river.id,candidates.map(item=>item.river.id).sort()]))
      .toEqual([['center',['left','right']]])
    expect(result.unresolved).toEqual(['center'])
  })

  it('leaves multiple overlapping lake candidates, coincident tails and cycles unresolved',()=>{
    const applies=feature('one',[[.1,.1],[.6,.6]])
    const lake=feature('lake',[[.5,.5],[.7,.5],[.7,.7],[.5,.7]],'lake')
    const size={width:100,height:100}
    expect(analyzeRivers([applies],[lake,{...lake,id:'overlap'}],size,0).unresolved).toEqual(['one'])
    const tails=analyzeRivers([applies,feature('two',[[.9,.9],[.6,.6]])],[],size,0)
    expect(tails.ambiguous).toHaveLength(2)
    expect(tails.outlets).toHaveLength(0)
    const loop=analyzeRivers([
      feature('east',[[0,.25],[.5,.25],[.5,.75]]),
      feature('west',[[.65,.75],[.35,.75],[.25,.25]]),
    ],[],size,0)
    expect(loop.cycles).toEqual([['east','west']])
    expect(loop.outlets).toHaveLength(0)
    expect(loop.unresolved).toEqual(['east','west'])
  })
})
