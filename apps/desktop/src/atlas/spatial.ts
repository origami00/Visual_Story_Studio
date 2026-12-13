import { geometry, type Feature } from './api'
import type { Vertex } from '../maps/api'

type Edge = readonly [Vertex,Vertex]
type Shape = Pick<Feature,'id'|'atlasId'|'vertices'|'featureType'|'archived'>
export interface Contact {kind:'cross'|'touch'|'overlap'; point:Vertex}
export interface Gap {from:Vertex;to:Vertex;distance:number}
export interface Analysis {
  relation:'cross'|'touch'|'overlap'|'contains'|'within'|'apart'
  contacts:Contact[]
  truncated:boolean
  nearest:Gap
  ends:{side:'first'|'second';end:'start'|'end';gap:Gap}[]
}

const epsilon=1e-9
function edges(shape:Shape):Edge[] {
  const count=shape.vertices.length-(geometry(shape.featureType)==='area'?0:1)
  return Array.from({length:count},(_,i)=>[shape.vertices[i],shape.vertices[(i+1)%shape.vertices.length]])
}

const cross=(ax:number,ay:number,bx:number,by:number)=>ax*by-ay*bx
const clamp=(value:number)=>Math.max(0,Math.min(1,value))
export function along(a:Vertex,b:Vertex,t:number):Vertex {
  if(t===0)return a
  if(t===1)return b
  return [a[0]+(b[0]-a[0])*t,a[1]+(b[1]-a[1])*t]
}

// The source geometries use normalized map coordinates. Intersection is affine-
// invariant; Euclidean distances below are measured in the fixed image pixels.
export function intersection([a,b]:Edge,[c,d]:Edge):Contact|undefined {
  const rx=b[0]-a[0], ry=b[1]-a[1], sx=d[0]-c[0], sy=d[1]-c[1]
  const cx=c[0]-a[0], cy=c[1]-a[1]
  const det=cross(rx,ry,sx,sy)
  if(Math.abs(det)>epsilon*Math.hypot(rx,ry)*Math.hypot(sx,sy)){
    const t=cross(cx,cy,sx,sy)/det, u=cross(cx,cy,rx,ry)/det
    if(t< -epsilon||t>1+epsilon||u< -epsilon||u>1+epsilon)return
    return {kind:t>epsilon&&t<1-epsilon&&u>epsilon&&u<1-epsilon?'cross':'touch',point:along(a,b,clamp(t))}
  }
  if(Math.abs(cross(cx,cy,rx,ry))>epsilon*Math.hypot(rx,ry))return
  const axis=Math.abs(rx)>=Math.abs(ry)?0:1
  const delta=b[axis]-a[axis]
  if(!delta)return
  const t=(c[axis]-a[axis])/delta, u=(d[axis]-a[axis])/delta
  const low=Math.max(0,Math.min(t,u)), high=Math.min(1,Math.max(t,u))
  if(high<low-epsilon)return
  return {kind:high-low>epsilon?'overlap':'touch',point:along(a,b,clamp((low+high)/2))}
}

export function project(point:Vertex,[a,b]:Edge,width:number,height:number):Gap {
  const dx=(b[0]-a[0])*width, dy=(b[1]-a[1])*height
  const length=dx*dx+dy*dy
  const t=length?clamp(((point[0]-a[0])*width*dx+(point[1]-a[1])*height*dy)/length):0
  const to=along(a,b,t)
  return {from:point,to,distance:Math.hypot((point[0]-to[0])*width,(point[1]-to[1])*height)}
}

function closest(point:Vertex,segments:Edge[],width:number,height:number):Gap {
  let nearest=project(point,segments[0],width,height)
  for(let i=1;i<segments.length;i++){
    const gap=project(point,segments[i],width,height)
    if(gap.distance<nearest.distance)nearest=gap
  }
  return nearest
}

function contains(point:Vertex,polygon:Edge[]):boolean {
  let inside=false
  for(const [a,b] of polygon){
    if((a[1]>point[1])!==(b[1]>point[1])&&
       point[0]<(b[0]-a[0])*(point[1]-a[1])/(b[1]-a[1])+a[0])inside=!inside
  }
  return inside
}

export function analyzePair(first:Shape,second:Shape,width:number,height:number):Analysis|undefined {
  if(first.id===second.id||first.atlasId!==second.atlasId||first.archived||second.archived||
    !Number.isFinite(width)||!Number.isFinite(height)||width<=0||height<=0)return
  const a=edges(first), b=edges(second)
  if(!a.length||!b.length)return
  const contacts:Contact[]=[]
  let truncated=false, crossed=false, overlapped=false
  for(const x of a)for(const y of b){
    const hit=intersection(x,y)
    if(!hit)continue
    crossed ||=hit.kind==='cross'
    overlapped ||=hit.kind==='overlap'
    if(contacts.some(old=>old.kind===hit.kind&&Math.abs(old.point[0]-hit.point[0])<=epsilon&&Math.abs(old.point[1]-hit.point[1])<=epsilon))continue
    if(contacts.length<24)contacts.push(hit)
    else truncated=true
  }
  const polygonA=geometry(first.featureType)==='area', polygonB=geometry(second.featureType)==='area'
  let nearest:Gap
  if(contacts.length){
    nearest={from:contacts[0].point,to:contacts[0].point,distance:0}
  }else{
    nearest=closest(first.vertices[0],b,width,height)
    for(const point of first.vertices.slice(1)){
      const gap=closest(point,b,width,height)
      if(gap.distance<nearest.distance)nearest=gap
    }
    for(const point of second.vertices){
      const gap=closest(point,a,width,height)
      if(gap.distance<nearest.distance)nearest={from:gap.to,to:gap.from,distance:gap.distance}
    }
  }
  let relation:Analysis['relation']='apart'
  if(overlapped)relation='overlap'
  else if(crossed)relation='cross'
  else if(contacts.length)relation='touch'
  else if(polygonA&&contains(second.vertices[0],a))relation='contains'
  else if(polygonB&&contains(first.vertices[0],b))relation='within'
  const ends:Analysis['ends']=[]
  function addEnds(shape:Shape,side:'first'|'second',target:Edge[]){
    for(const end of ['start','end'] as const){
      const point=shape.vertices[end==='start'?0:shape.vertices.length-1]
      ends.push({side,end,gap:closest(point,target,width,height)})
    }
  }
  if(!polygonA)addEnds(first,'first',b)
  if(!polygonB)addEnds(second,'second',a)
  return {relation,contacts,truncated,nearest,ends}
}
