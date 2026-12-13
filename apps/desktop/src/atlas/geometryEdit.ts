import {geometry,type FeatureFields} from './api'
import {along,intersection,project} from './spatial'
import type {Vertex} from '../maps/api'

type Shape=Pick<FeatureFields,'vertices'|'featureType'>
export type Size={width:number;height:number}
export const validPoint=(p:Vertex)=>p.every(n=>Number.isFinite(n)&&n>=0&&n<=1)
const same=(a:Vertex,b:Vertex)=>a[0]===b[0]&&a[1]===b[1]
export const sameVertices=(a:Vertex[],b:Vertex[])=>a.length===b.length&&a.every((p,i)=>same(p,b[i]))
export const edgeCount=(s:Shape)=>Math.max(0,s.vertices.length-(geometry(s.featureType)==='area'?0:1))
export function insertOnEdge(shape:Shape,index:number,percent:number){
  const vs=shape.vertices
  if(!Number.isInteger(index)||index<0||index>=edgeCount(shape)||vs.length>=512||vs.length<2||
     !Number.isFinite(percent)||percent<=0||percent>=100)return
  const a=vs[index],b=vs[(index+1)%vs.length]
  if(!validPoint(a)||!validPoint(b)||same(a,b))return
  const point=along(a,b,percent/100)
  if(same(point,a)||same(point,b)||!validPoint(point))return
  return {point,index:index+1,vertices:[...vs.slice(0,index+1),point,...vs.slice(index+1)]}
}
export interface Snap {point:Vertex;distance:number;indices:number[]}
// Differences up to .01 fixed-image pixels are displayed as separate candidates.
// Adjacent edges that meet at exactly the same coordinate share one candidate.
export function snapChoices(from:Vertex,target:Shape,mode:'vertex'|'edge',size:Size,tolerance:number):Snap[]{
  const {width,height}=size
  if(!validPoint(from)||![width,height].every(n=>Number.isFinite(n)&&n>0)||!Number.isFinite(tolerance)||tolerance<0)return []
  const candidates:Snap[]=[]
  const vs=target.vertices, count=mode==='vertex'?vs.length:edgeCount(target)
  for(let i=0;i<count;i++){
    const a=vs[i],b=vs[(i+1)%vs.length]
    if(!validPoint(a)||mode==='edge'&&(!validPoint(b)||same(a,b)))continue
    const point=mode==='vertex'?a:project(from,[a,b],width,height).to
    const distance=Math.hypot((point[0]-from[0])*width,(point[1]-from[1])*height)
    if(distance<=tolerance)candidates.push({point,distance,indices:[i]})
  }
  if(!candidates.length)return []
  const best=Math.min(...candidates.map(c=>c.distance))
  const byPoint=new Map<string,Snap>()
  for(const option of candidates){
    if(option.distance>best+.01)continue
    const key=JSON.stringify(option.point),old=byPoint.get(key)
    if(old)old.indices.push(...option.indices)
    else byPoint.set(key,option)
  }
  return [...byPoint.values()]
}
export function snapIssue(shape:Shape,index:number,point:Vertex):string{
  const vs=shape.vertices
  if(!vs[index]||!validPoint(point))return '顶点坐标超出底图。'
  if(same(vs[index],point))return '当前顶点已经对齐。'
  const closed=geometry(shape.featureType)==='area'
  if(vs.some((p,i)=>i!==index && (closed||Math.abs(i-index)===1) && same(p,point)))
    return '此位置会形成重复顶点。'
  if(closed&&vs.length>=3){
    const next=vs.map((v,i)=>i===index?point:v)
    let doubleArea=0
    for(let i=0;i<next.length;i++){
      const j=(i+1)%next.length
      doubleArea+=next[i][0]*next[j][1]-next[i][1]*next[j][0]
      if(i!==index&&j!==index)continue
      for(let k=0;k<next.length;k++){
        const l=(k+1)%next.length
        if([k,l].some(end=>end===i||end===j))continue
        if(intersection([next[i],next[j]],[next[k],next[l]]))return '此位置会使闭合轮廓自交。'
      }
    }
    if(Math.abs(doubleArea)<=1e-9)return '此位置会使闭合轮廓面积趋近于零。'
  }
  return ''
}
export interface GeometryFrame {vertices:Vertex[];vertex:number}
export interface GeometryHistory {past:GeometryFrame[];future:GeometryFrame[]}
export function changedGeometry(history:GeometryHistory,current:GeometryFrame):GeometryHistory{
  return {past:[...history.past.slice(-99),current],future:[]}
}
export function stepGeometry(history:GeometryHistory,current:GeometryFrame,redo:boolean){
  const stack=redo?history.future:history.past
  const restored=stack[stack.length-1]
  if(!restored)return
  return {restored,history:redo?{past:[...history.past,current],future:stack.slice(0,-1)}:
    {past:stack.slice(0,-1),future:[...history.future,current]}}
}
