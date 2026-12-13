import {describe,expect,it} from 'vitest'
import {changedGeometry,insertOnEdge,sameVertices,snapChoices,snapIssue,stepGeometry,type GeometryFrame,type GeometryHistory} from '../src/atlas/geometryEdit'
import type {FeatureType} from '../src/atlas/api'
import type {Vertex} from '../src/maps/api'

const shape=(featureType:FeatureType,vertices:Vertex[])=>({featureType,vertices})
const line=shape('river',[[.1,.2],[.9,.2],[.9,.8]]), area=shape('terrain',[[.1,.1],[.9,.1],[.9,.9],[.1,.9]])
describe('editable geometry on the original fixed image',()=>{
  it('subdivides selected open and closing edges without moving endpoints',()=>{
    const middle=insertOnEdge(line,0,25)!
    expect(middle.point[0]).toBeCloseTo(.3);expect(middle.index).toBe(1);expect(middle.vertices.slice(2)).toEqual(line.vertices.slice(1))
    const closed=insertOnEdge(area,3,50)!
    expect(closed.point).toEqual([.1,.5]);expect(closed.index).toBe(4);expect(closed.vertices.slice(0,4)).toEqual(area.vertices)
    expect(insertOnEdge(line,2,50)).toBeUndefined()
  })
  it('rejects zero length, out-of-frame data, endpoint duplication and capacity overflow',()=>{
    for(const percent of [0,100,101,-1,NaN])expect(insertOnEdge(line,0,percent)).toBeUndefined()
    for(const vs of [[[0,0],[0,0]],[[0,1],[-.2,1]],[[0,0],[NaN,.3]]] as Vertex[][])
      expect(insertOnEdge(shape('road',vs),0,50)).toBeUndefined()
    expect(insertOnEdge(shape('road',Array.from({length:512},(_,i)=>[i/512,0])),0,50)).toBeUndefined()
    expect(snapIssue(area,0,area.vertices[3])).toContain('重复')
    expect(snapIssue(line,1,line.vertices[1])).toContain('已经对齐')
    expect(snapIssue(line,1,[1.1,.1])).toContain('超出')
    expect(snapIssue(area,0,[.5,.98])).toContain('自交')
    expect(snapIssue(shape('terrain',[[.1,.1],[.9,.1],[.5,.7]]),2,[.5,.1])).toContain('面积')
  })
  it('projects in fixed-image pixels, independent of display zoom or aspect ratio',()=>{
    const target=shape('shoreline',[[0,0],[1,1]]),point:Vertex=[0,1]
    const [wide]=snapChoices(point,target,'edge',{width:200,height:100},100)
    expect(wide.point[0]).toBeCloseTo(.2);expect(wide.point[1]).toBeCloseTo(.2)
    expect(wide.distance).toBeCloseTo(Math.sqrt(8000))
    expect(snapChoices(point,target,'edge',{width:200,height:100},80)).toEqual([])
    expect(snapChoices(point,area,'edge',{width:0,height:100},100)).toEqual([])
  })
  it('preserves equal candidates at different coordinates and merges the same endpoint across segments',()=>{
    const size={width:100,height:100}, target=shape('road',[[.2,.5],[.8,.5],[.8,.5]])
    const choices=snapChoices([.5,.5],target,'vertex',size,31)
    expect(choices.map(c=>c.indices)).toEqual([[0],[1,2]])
    expect(snapChoices([.1,.1],area,'edge',size,0)).toEqual([{point:[.1,.1],distance:0,indices:[0,3]}])
    expect(snapChoices([.5,.4],shape('road',[[.1,.1],[.1,.1]]),'edge',size,100)).toEqual([])
  })
  it('undoes and redoes exact vertices plus selection, dropping the future on a new edit',()=>{
    const initial:GeometryFrame={vertices:line.vertices,vertex:0},after={vertices:insertOnEdge(line,0,50)!.vertices,vertex:1}
    const empty:GeometryHistory={past:[],future:[]},h=changedGeometry(empty,initial),undo=stepGeometry(h,after,false)!
    expect(undo.restored).toEqual(initial)
    expect(stepGeometry(undo.history,initial,true)?.restored).toEqual(after)
    expect(changedGeometry(undo.history,initial).future).toEqual([])
    expect(sameVertices(initial.vertices,after.vertices)).toBe(false)
  })
})
