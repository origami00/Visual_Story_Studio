import type {Feature} from './api'
import type {Vertex} from '../maps/api'
import {roadVertexLimit} from './roadNetwork'

export interface Choice {id:string;index:number}
interface RoadEntry {id:string;end:number;revision:number}
export interface RoadInput {atlasId:string;width:number;height:number;roads:RoadEntry[];coordinates:Float64Array}
export interface RoadQuery {input?:RoadInput;stops?:[Choice,Choice]}
export interface ComponentSummary {roadIndices:number[];vertices:number;ends:[number,number][]}
export interface CompactPath {segments:Float64Array;pixels:number}
export interface RoadResult {groups?:ComponentSummary[];path?:CompactPath|null;disconnected?:[number,number]}
export type WorkerReply=RoadResult|{error:string}
export interface LocatedStop {road:Feature;index:number}

// Send only saved geometry and identity. The original authoring objects stay on the UI thread.
export async function packRoads(roads:Feature[],atlasId:string,size:{width:number;height:number},isCurrent=()=>true):Promise<RoadInput> {
  if(roads.some(r=>r.atlasId!==atlasId||r.archived||r.featureType!=='road'))throw Error('道路已离开当前图册或已归档，请重新读取。')
  const count=roads.reduce((total,road)=>total+road.vertices.length,0)
  if(count>roadVertexLimit)throw Error('本图册超过 65,536 个道路顶点，无法完整核对路网。')
  const coordinates=new Float64Array(count*2),entries:RoadEntry[]=[]
  let offset=0,sliceStart=performance.now()
  for(const road of roads){
    // Native roads have at most 512 vertices. Yield between roads on a large
    // frame so that packing the transferable buffer also remains cancellable.
    if(count>=8192&&(!offset||performance.now()-sliceStart>=6)){
      await new Promise<void>(resolve=>setTimeout(resolve,0))
      if(!isCurrent())throw Error('路网计算已取消。')
      sliceStart=performance.now()
    }
    for(const [x,y] of road.vertices){coordinates[offset++]=x;coordinates[offset++]=y}
    entries.push({id:road.id,revision:road.revision,end:offset})
  }
  return {atlasId,width:size.width,height:size.height,roads:entries,coordinates}
}

export function routePoints(roads:Feature[],start:Choice,path:CompactPath):Vertex[]{
  const road=roads.find(r=>r.id===start.id)
  const first=road?.vertices[start.index]
  if(!first)throw Error('道路起点已变化。')
  const points=[first]
  for(let i=0;i<path.segments.length;i+=4){
    const index=path.segments[i],to=path.segments[i+2]
    points.push(roads[index].vertices[to])
  }
  return points
}

export function pixelText(value:number){return value>0&&value<.01?value.toPrecision(2):value.toFixed(2)}
