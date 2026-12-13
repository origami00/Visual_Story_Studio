import {describe,expect,it} from 'vitest'
import {packRoads,pixelText,routePoints} from './roadAnalysis'
import type {Feature} from './api'
import type {Vertex} from '../maps/api'
import {buildRoadNetwork,shortestRoadPath} from './roadNetwork'

const atlas='港湾',raster={width:200,height:100}
const road=(id:string,vertices:Vertex[],overrides:Partial<Feature>={}):Feature=>({
  id,atlasId:atlas,featureType:'road',name:id,revision:4,vertices,loreEntityId:null,generationId:null,description:'',archived:false,...overrides,
})
const stop=(road:Feature,index:number)=>({road,index})
describe('fixed atlas road geometry',()=>{
  it('uses the minimum traversed pixel length, source segments and reverse direction',()=>{
    const start:Vertex=[.1,.2],join:Vertex=[.4,.2],finish:Vertex=[.4,.6]
    const trunk=road('甲',[start,join,[.9,.2]])
    const short=road('乙',[finish,join])
    const detour=road('迂回',[start,[.1,.8],finish])
    const graph=buildRoadNetwork([trunk,short,detour],atlas,raster)
    const path=shortestRoadPath(graph,stop(trunk,0),stop(short,0))!
    expect(path.points).toEqual([start,join,finish]);expect(path.pixels).toBeCloseTo(100)
    expect(path.steps.map(s=>[s.road.id,s.road.revision,s.from,s.to])).toEqual([['甲',4,0,1],['乙',4,1,0]])
    expect(path.steps[0].pixels).toBeCloseTo(60);expect(path.steps[1].pixels).toBeCloseTo(40)
    expect(shortestRoadPath(graph,stop(short,0),stop(trunk,0))?.points).toEqual([finish,join,start])
  })
  it('recomputes the optimum on a non-square fixed image',()=>{
    const start:Vertex=[.1,.1],end:Vertex=[.5,.5]
    const above=road('上',[start,[.1,.7],end]),right=road('右',[start,[.7,.1],end])
    const route=(width:number,height:number)=>shortestRoadPath(buildRoadNetwork([above,right],atlas,{width,height}),stop(above,0),stop(right,2))
    expect(route(200,50)?.steps[0].road.id).toBe('上')
    expect(route(50,200)?.steps[0].road.id).toBe('右')
  })
  it('keeps interior crossings, a T without a shared vertex and tiny gaps disconnected',()=>{
    const a=road('东西',[[0,.5],[1,.5]]),b=road('南北',[[.4,0],[.4,1]])
    const t=road('支线',[[.7,.2],[.7,.5]]),gap=road('尽头',[[.99999999,.5],[.8,1]])
    const g=buildRoadNetwork([a,b,t,gap],atlas,raster)
    expect(g.groups.map(c=>[c.vertices,c.ends.length])).toEqual(Array(4).fill([2,2]))
    for(const r of [b,t,gap])expect(shortestRoadPath(g,stop(a,1),stop(r,1))).toBeNull()
  })
  it('handles coincident stops, loops and repeated points without zero-length legs',()=>{
    const a=road('环道',[[0,0],[0,0],[1,0],[1,1],[0,0]])
    const spur=road('支道',[[1,0],[1,.4]])
    const g=buildRoadNetwork([a,spur],atlas,raster)
    expect(g.groups).toHaveLength(1);expect(g.groups[0].ends).toEqual([stop(spur,1)])
    expect(shortestRoadPath(g,stop(a,0),stop(a,4))).toEqual({points:[[0,0]],steps:[],pixels:0})
    expect(shortestRoadPath(g,stop(a,1),stop(spur,1))?.steps.map(s=>s.pixels)).toEqual([200,40])
  })
  it('chooses a stable equal path and excludes other atlases, archived roads and rivers',()=>{
    const a=road('a',[[0,0],[1,0]]),b=road('b',a.vertices)
    const extra=[road('旧路',a.vertices,{archived:true}),road('隔图',a.vertices,{atlasId:'其他'}),road('河流',a.vertices,{featureType:'river'})]
    for(const list of [[a,...extra,b],[b,...extra,a]]){
      const g=buildRoadNetwork(list,atlas,raster)
      expect([...g.roadNodes.keys()]).toEqual(['a','b'])
      expect(shortestRoadPath(g,stop(b,0),stop(b,1))?.steps[0].road.id).toBe('a')
      expect(g.groups[0].ends).toHaveLength(2)
    }
  })
  it('rejects invalid dimensions, coordinates and oversized networks explicitly',()=>{
    const a=road('测试',[[0,0],[1,1]])
    expect(()=>buildRoadNetwork([a],atlas,{width:0,height:10})).toThrow('尺寸')
    expect(()=>buildRoadNetwork([road('越界',[[0,0],[1,1.1]])],atlas,raster)).toThrow('坐标')
    expect(()=>buildRoadNetwork([road('长路',Array<Vertex>(65537).fill([0,0]))],atlas,raster)).toThrow('完整核对')
    expect(()=>shortestRoadPath(buildRoadNetwork([a],atlas,raster),stop(a,0),stop(a,7))).toThrow('顶点')
  })
})


describe('road worker input and rendered path',()=>{
  it('transfers saved coordinates and identity while retaining the authored geometry',async()=>{
    const a=road('近岸',[[0,0],[.25,0]],{description:'作者工作笔记'})
    const b=road('渡桥',[[.25,0],[.25,1]])
    const wire=await packRoads([a,b],atlas,raster)
    const clone=structuredClone(wire,{transfer:[wire.coordinates.buffer]})
    expect(wire.coordinates.byteLength).toBe(0)
    expect([...clone.coordinates]).toEqual([0,0,.25,0,.25,0,.25,1])
    expect(clone.roads).toEqual([{id:a.id,end:4,revision:4},{id:b.id,end:8,revision:4}])
    expect(JSON.stringify(clone)).not.toContain('作者工作笔记')
    expect(routePoints([a,b],{id:b.id,index:1},{segments:Float64Array.of(1,1,0,100,0,1,0,50),pixels:150}))
      .toEqual([[.25,1],[.25,0],[0,0]])
  })
  it('rejects another atlas, hidden road and other feature types before transfer',async()=>{
    for(const feature of [road('归档',[],{archived:true}),road('外图',[],{atlasId:'另一图'}),road('河',[],{featureType:'river'})]){
      await expect(packRoads([feature],atlas,raster)).rejects.toThrow('当前图册')
    }
  })
  it('can stop packing a large frame before transferring it',async()=>{
    const points=Array.from({length:512},(_,i):Vertex=>[i/511,.5])
    const roads=Array.from({length:16},(_,i)=>road(String(i),points))
    const task=packRoads(roads,atlas,raster,()=>false)
    await expect(task).rejects.toThrow('已取消')
  })
  it('preserves subpixel source distances in the visible measurement',()=>{
    expect(pixelText(0)).toBe('0.00');expect(Number(pixelText(.000012))).toBe(.000012)
    expect(pixelText(16.438)).toBe('16.44')
  })
})
