import type {Vertex} from '../maps/api'
import type {Feature} from './api'

type Size = {width:number;height:number}
type Mouth = {river:Feature;point:Vertex}
type Candidate = {river:Feature;point:Vertex;gap:number;atTail:boolean}
export type Link = {from:Mouth;to:Candidate}
export type Ambiguity = {from:Mouth;candidates:Candidate[]}
export type Outlet = {mouth:Mouth;lake?:Feature;riverIds:string[];lengthPx:number}
export type RiverReport = {
  riverCount:number; links:Link[]; ambiguous:Ambiguity[]; outlets:Outlet[]; cycles:string[][];
  unresolved:string[];
}

function distance(a:Vertex,b:Vertex,size:Size) {
  return Math.hypot((a[0]-b[0])*size.width,(a[1]-b[1])*size.height)
}

function project(point:Vertex, a:Vertex, b:Vertex, size:Size):Vertex {
  const dx=(b[0]-a[0])*size.width, dy=(b[1]-a[1])*size.height
  const denominator=dx*dx+dy*dy
  if (!denominator) return a
  const factor=Math.max(0,Math.min(1,(
    (point[0]-a[0])*size.width*dx+(point[1]-a[1])*size.height*dy
  )/denominator))
  return [a[0]+factor*(b[0]-a[0]),a[1]+factor*(b[1]-a[1])]
}

function closest(point:Vertex, vertices:Vertex[], size:Size, closed=false) {
  let result=vertices[0], gap=distance(point,result,size)
  const count=closed?vertices.length:vertices.length-1
  for(let index=0;index<count;index++) {
    const candidate=project(point,vertices[index],vertices[(index+1)%vertices.length],size)
    const projected=distance(point,candidate,size)
    if(projected<gap){result=candidate;gap=projected}
  }
  return {point:result,gap}
}

function inside(point:Vertex, vertices:Vertex[]) {
  const [x,y]=point
  let contained=false
  for(let index=0;index<vertices.length;index++) {
    const [ax,ay]=vertices[index], [bx,by]=vertices[(index+1)%vertices.length]
    if((ay>y)!==(by>y) && x<(bx-ax)*(y-ay)/(by-ay)+ax)contained=!contained
  }
  return contained
}

function length(river:Feature,size:Size) {
  let total=0
  for(let index=1;index<river.vertices.length;index++){
    total+=distance(river.vertices[index-1],river.vertices[index],size)
  }
  return total
}

const sameDistance=0.01
export const riverLimit=128
export const segmentLimit=8192

export function analyzeRivers(rivers:Feature[],lakes:Feature[],size:Size,tolerance:number):RiverReport {
  if(!Number.isFinite(size.width)||!Number.isFinite(size.height)||size.width<=0||size.height<=0 ||
    !Number.isFinite(tolerance)||tolerance<0||tolerance>Math.max(size.width,size.height)) throw Error('请核对图面像素与近接阈值。')
  const lines=rivers.filter(river=>river.featureType==='river'&&!river.archived&&river.vertices.length>=2)
  const water=lakes.filter(lake=>lake.featureType==='lake'&&!lake.archived&&lake.vertices.length>=3)
  const segments=lines.reduce((sum,river)=>sum+river.vertices.length-1,0)+water.reduce((sum,lake)=>sum+lake.vertices.length,0)
  if (lines.length>riverLimit||segments>segmentLimit) throw Error('图面线段较多，请缩小分析范围后重试。')
  const links:Link[]=[], ambiguous:Ambiguity[]=[]
  const mouths=new Map(lines.map(river=>[river.id,{river,point:river.vertices[river.vertices.length-1]}]))
  const blocked=new Set<string>(), next=new Map<string,string>()
  for(const from of mouths.values()){
    const candidates:Candidate[]=[]
    for(const river of lines) {
      if(river.id===from.river.id)continue
      const nearest=closest(from.point,river.vertices,size)
      if(nearest.gap>tolerance+1e-7)continue
      candidates.push({river,...nearest,atTail:distance(nearest.point,mouths.get(river.id)!.point,size)<=1e-7})
    }
    candidates.sort((a,b)=>a.gap-b.gap||a.river.id.localeCompare(b.river.id))
    const first=candidates[0]
    if(!first)continue
    const near=candidates.filter(candidate=>candidate.gap<=first.gap+sameDistance)
    if(near.length!==1||first.atTail){
      ambiguous.push({from,candidates:near})
      blocked.add(from.river.id)
    } else {
      links.push({from,to:first})
      next.set(from.river.id,first.river.id)
    }
  }

  const outlets=new Map<string,Outlet>()
  const cycles=new Map<string,string[]>()
  const unresolved=new Set<string>()
  for(const river of lines) {
    const visited:string[]=[]
    let tail=river.id
    while(next.has(tail) && !visited.includes(tail)) {
      visited.push(tail)
      tail=next.get(tail)!
    }
    const repeated=visited.indexOf(tail)
    if(repeated!==-1){
      const cycle=visited.slice(repeated).sort()
      cycles.set(cycle.join(','),cycle)
      unresolved.add(river.id)
      continue
    }
    if(blocked.has(tail)){
      unresolved.add(river.id)
      continue
    }
    const mouth=mouths.get(tail)!
    const matching=water.filter(lake=>inside(mouth.point,lake.vertices)||closest(mouth.point,lake.vertices,size,true).gap<=tolerance+1e-7)
    if(matching.length>1){
      unresolved.add(river.id)
      continue
    }
    const lake=matching[0]
    const key=lake ? 'lake:'+lake.id : 'river:'+tail
    const outlet=outlets.get(key)??{mouth,lake,riverIds:[],lengthPx:0}
    outlet.riverIds.push(river.id)
    outlet.lengthPx+=length(river,size)
    outlets.set(key,outlet)
  }
  return {riverCount:lines.length,links,ambiguous,outlets:[...outlets.values()],cycles:[...cycles.values()],unresolved:[...unresolved]}
}
