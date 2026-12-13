import {describe,expect,it} from 'vitest'
import {leaves,maxViews,validLayout,type Node,type Split,type View} from '../layout'
import type {Spec} from '../workspaceWindows/api'
import {capture,checked,layoutPlan,type Directory} from './model'

const script:View={id:'script',kind:'script'}
const reference:View={id:'ref',kind:'preview'}
const pair=(id:string,first:Node,second:Node):Split=>({id,first,second,axis:'x',ratio:.62})
const bounds={width:1080,height:720}
const two=pair('layout-1',reference,script)
const key=(n:number)=>'00000000-0000-4000-8000-'+String(n).padStart(12,'0')
const project=key(1)
function example():Directory{
  return {
    projectId:project,snapshot:'3'.repeat(64),
    spaces:[{id:key(2),primary:true,name:'日常',archived:false,description:'',revision:1,updatedAt:1,
      layouts:[{id:key(3),name:'双栏',profile:'single',revision:1,updatedAt:1,version:1,
        active:true,available:true,geometry:{tree:two}}]}],
  }
}
function slot():Spec{
  return {role:'reference',target:{chapterId:key(4),documentId:key(5),workId:key(6)},
    placement:{x:33,y:66,width:900,height:530,preferOther:true}}
}
describe('工作空间的可移植布局',()=>{
  it('仅复制几何形状与同项目引用，保持设备位置私有',()=>{
    const source=structuredClone(two),device=slot()
    const geometry=capture(source,[device])
    source.ratio=.9
    device.target.chapterId=key(7)
    expect(geometry).toEqual({tree:two,slots:[{role:'reference',target:slot().target}]})
    expect(capture(two)).not.toHaveProperty('slots')
    expect(capture(two,[])).toHaveProperty('slots',[])
    expect(()=>capture(two,[slot(),slot(),slot(),slot()])).toThrow()
    expect(()=>capture({...two,first:script})).toThrow()
  })
  it('验证目录归属、唯一身份和乐观锁',()=>{
    const d=example()
    expect(checked(d,project)).toBe(d)
    expect(()=>checked(d,key(9))).toThrow('WORKSPACE_SCOPE')
    const another={...structuredClone(d.spaces[0]),primary:false,id:key(7)}
    d.spaces.push(another)
    expect(()=>checked(d,project)).toThrow()
    another.layouts[0].id=key(9)
    expect(checked(d,project)).toBe(d)
    another.layouts[0].revision=0
    expect(()=>checked(d,project)).toThrow()
    another.layouts[0].revision=1
    another.primary=true
    expect(()=>checked(d,project)).toThrow()
    d.spaces.shift()
    another.archived=true
    expect(()=>checked(d,project)).toThrow()
  })
  it('未知版本可见且只能保留，拒绝把未知数据应用为几何布局',()=>{
    const d=example()
    const layout=d.spaces[0].layouts[0]
    layout.version=37
    expect(()=>checked(d,project)).toThrow()
    layout.geometry=null
    expect(()=>checked(d,project)).toThrow()
    layout.available=false
    expect(checked(d,project)).toBe(d)
    layout.version=1
    layout.geometry={tree:two,slots:[slot()]}
    expect(()=>checked(d,project)).toThrow()
    layout.geometry=capture(two,[slot()])
    expect(checked(d,project)).toBe(d)
  })
  it('局部应用只更换正文区域，主正文和既有对照面板均保持原身份',()=>{
    const plan=layoutPlan(two,two,'inside',bounds)
    const next=plan.next as Split
    expect(next.first).toBe(reference)
    expect(next.id).toBe(two.id)
    expect(next.ratio).toBe(two.ratio)
    expect((next.second as Split).second).toBe(script)
    expect(plan.added.map(v=>v.kind)).toEqual(['preview'])
    expect(plan.removed).toEqual([])
    expect(validLayout(next)).toBe(true)
    expect(two.second).toBe(script)
  })
  it('合并按可见实例计数只补差量，重复应用不会继续拆分',()=>{
    const desired=pair('outer',two,pair('inner',{id:'ref-2',kind:'preview'},{id:'outline',kind:'tree'}))
    const first=layoutPlan(two,desired,'merge',bounds)
    expect(first.added.map(v=>v.kind)).toEqual(['preview','tree'])
    expect(first.removed).toEqual([])
    expect(leaves(first.next)[0]).toBe(reference)
    expect(validLayout(first.next)).toBe(true)
    const again=layoutPlan(first.next,desired,'merge',bounds)
    expect(again.next).toEqual(first.next)
    expect(again.added).toEqual([])
    const replace=layoutPlan(first.next,two,'replace',bounds)
    expect(replace.next).toEqual(two)
    expect(replace.removed).toHaveLength(2)
  })
  it('上限处收起不适配区域，组合超限时保留原布局',()=>{
    let node:Node=script
    for(let i=1;i<maxViews;i++)node=pair('split-'+i,node,{id:'p-'+i,kind:'preview'})
    const plan=layoutPlan(node,two,'merge',{width:370,height:360})
    expect(plan.hidden.length).toBeGreaterThan(0)
    expect(()=>layoutPlan(node,two,'inside',bounds)).toThrow(/24/)
    expect(leaves(node)).toHaveLength(maxViews)
  })
})
