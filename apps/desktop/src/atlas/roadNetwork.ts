import type {Vertex} from '../maps/api'
import type {Feature} from './api'

export const roadVertexLimit=65536
export type RoadShape=Pick<Feature,'id'|'vertices'|'atlasId'|'featureType'|'archived'|'revision'>
export interface RoadStop { road:RoadShape; index:number }
export interface RoadStep { road:RoadShape; from:number; to:number; pixels:number }
interface Node { point:Vertex; source:RoadStop; edges:Edge[]; component:number }
interface Edge { next:number; step:RoadStep }
export interface RoadComponent { roads:RoadShape[]; vertices:number; ends:RoadStop[] }
export interface RoadNetwork {nodes:Node[]; roadNodes:Map<string,number[]>; groups:RoadComponent[]}
export interface RoadPath {steps:RoadStep[]; points:Vertex[]; pixels:number}

export function buildRoadNetwork(features:RoadShape[],atlasId:string,size:{width:number;height:number}):RoadNetwork {
  if(![size.width,size.height].every(n=>Number.isSafeInteger(n)&&n>0))throw Error('固定底图尺寸无效。')
  const roads=features.filter(f=>f.atlasId===atlasId&&f.featureType==='road'&&!f.archived)
    .sort((a,b)=>a.id<b.id?-1:a.id>b.id?1:0)
  if(roads.reduce((sum,r)=>sum+r.vertices.length,0)>roadVertexLimit)throw Error('本图册超过 65,536 个道路顶点，无法完整核对路网。')
  const nodes:Node[]=[],roadNodes=new Map<string,number[]>(),positionIds=new Map<string,number>()
  for(const road of roads){
    if(road.vertices.length<2)throw Error('已保存的道路缺少顶点。')
    const ids:number[]=[]
    for(const [index,point] of road.vertices.entries()){
      if(!point.every(n=>Number.isFinite(n)&&n>=0&&n<=1))throw Error('已保存的道路坐标超出固定底图。')
      const key=point.join(',')
      let id=positionIds.get(key)
      if(id===undefined){
        id=nodes.length;positionIds.set(key,id)
        nodes.push({point,source:{road,index},edges:[],component:-1})
      }
      const prev=ids.at(-1)
      if(prev!==undefined&&prev!==id){
        const [x,y]=nodes[prev].point
        const pixels=Math.hypot((point[0]-x)*size.width,(point[1]-y)*size.height)
        nodes[prev].edges.push({next:id,step:{road,from:index-1,to:index,pixels}})
        nodes[id].edges.push({next:prev,step:{road,from:index,to:index-1,pixels}})
      }
      ids.push(id)
    }
    roadNodes.set(road.id,ids)
  }
  const groups:RoadComponent[]=[]
  for(let first=0;first<nodes.length;first++){
    if(nodes[first].component>=0)continue
    const group={roads:[] as RoadShape[],vertices:0,ends:[] as RoadStop[]}
    const index=groups.length, stack=[first]
    groups.push(group);nodes[first].component=index
    while(stack.length){
      const node=nodes[stack.pop()!]
      group.vertices++
      const neighbors=new Set(node.edges.map(edge=>edge.next))
      if(neighbors.size<=1)group.ends.push(node.source)
      for(const next of neighbors)if(nodes[next].component<0){nodes[next].component=index;stack.push(next)}
    }
  }
  for(const road of roads)groups[nodes[roadNodes.get(road.id)![0]].component].roads.push(road)
  return {nodes,roadNodes,groups}
}

interface Entry { id:number; distance:number }
const before=(a:Entry,b:Entry)=>a.distance<b.distance||(a.distance===b.distance&&a.id<b.id)
class Queue {
  private entries:Entry[]=[]
  push(entry:Entry){
    let i=this.entries.length
    this.entries.push(entry)
    while(i>0){
      const parent=Math.floor((i-1)/2)
      if(!before(entry,this.entries[parent]))break
      this.entries[i]=this.entries[parent];i=parent
    }
    this.entries[i]=entry
  }
  pop(){
    const first=this.entries[0],last=this.entries.pop()
    if(!last||!this.entries.length)return first
    let i=0
    for(let child=1;child<this.entries.length;child=2*i+1){
      if(child+1<this.entries.length&&before(this.entries[child+1],this.entries[child]))child++
      if(!before(this.entries[child],last))break
      this.entries[i]=this.entries[child];i=child
    }
    this.entries[i]=last
    return first
  }
}

export function shortestRoadPath(net:RoadNetwork,start:RoadStop,end:RoadStop):RoadPath|null {
  const source=net.roadNodes.get(start.road.id)?.[start.index],target=net.roadNodes.get(end.road.id)?.[end.index]
  if(source===undefined||target===undefined)throw Error('所选道路顶点已变化。')
  if(net.nodes[source].component!==net.nodes[target].component)return null
  const distances=new Float64Array(net.nodes.length).fill(Infinity)
  const via=new Map<number,{prev:number;step:RoadStep}>(), queue=new Queue()
  distances[source]=0;queue.push({id:source,distance:0})
  for(let current=queue.pop();current;current=queue.pop()){
    if(current.id===target)break
    if(current.distance!==distances[current.id])continue
    for(const {next,step} of net.nodes[current.id].edges){
      const distance=current.distance+step.pixels
      if(distance>=distances[next])continue
      distances[next]=distance;via.set(next,{prev:current.id,step});queue.push({id:next,distance})
    }
  }
  const steps:RoadStep[]=[],points=[net.nodes[target].point]
  for(let here=target;here!==source;){
    const edge=via.get(here)!
    steps.push(edge.step);here=edge.prev;points.push(net.nodes[here].point)
  }
  return {steps:steps.reverse(),points:points.reverse(),pixels:distances[target]}
}
