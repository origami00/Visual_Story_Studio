import {buildRoadNetwork,roadVertexLimit,shortestRoadPath,type RoadNetwork,type RoadShape} from './roadNetwork'
import type {RoadInput,RoadQuery,WorkerReply} from './roadAnalysis'
import type {Vertex} from '../maps/api'

let network:RoadNetwork|undefined
let roadById=new Map<string,RoadShape>(),indexById=new Map<string,number>()
function load(input:RoadInput){
  if(input.coordinates.length>2*roadVertexLimit)throw Error('路网超出完整分析范围。')
  let offset=0
  const roads:RoadShape[]=input.roads.map(row=>{
    if(!Number.isSafeInteger(row.end)||row.end<=offset||row.end%2||row.end>input.coordinates.length){
      throw Error('道路顶点范围已变化。')
    }
    const vertices:Vertex[]=[]
    while(offset<row.end){vertices.push([input.coordinates[offset],input.coordinates[offset+1]]);offset+=2}
    return {id:row.id,revision:row.revision,atlasId:input.atlasId,featureType:'road',archived:false,vertices}
  })
  if(offset!==input.coordinates.length)throw Error('道路顶点范围已变化。')
  network=buildRoadNetwork(roads,input.atlasId,input)
  roadById=new Map(roads.map(r=>[r.id,r]))
  indexById=new Map(roads.map((r,i)=>[r.id,i]))
}

// The panel owns this worker for exactly one atlas snapshot and fixed frame.
self.onmessage=(event:MessageEvent<RoadQuery>)=>{
  try{
    const {input,stops}=event.data
    if(input)load(input)
    if(!network)throw Error('请重新读取道路快照。')
    const reply:WorkerReply={}
    if(input)reply.groups=network.groups.map(group=>({
      roadIndices:group.roads.map(r=>indexById.get(r.id)!),vertices:group.vertices,
      ends:group.ends.map(s=>[indexById.get(s.road.id)!,s.index]),
    }))
    if(stops){
      const start=roadById.get(stops[0].id),end=roadById.get(stops[1].id)
      if(!start||!end)throw Error('所选道路顶点已变化。')
      const path=shortestRoadPath(network,{road:start,index:stops[0].index},{road:end,index:stops[1].index})
      if(!path){
        reply.path=null
        const source=network.roadNodes.get(start.id)![stops[0].index]
        const target=network.roadNodes.get(end.id)![stops[1].index]
        reply.disconnected=[network.nodes[source].component,network.nodes[target].component]
      }else{
        const segments=new Float64Array(path.steps.length*4)
        path.steps.forEach((step,i)=>{
          const j=i*4
          segments[j]=indexById.get(step.road.id)!;segments[j+1]=step.from;segments[j+2]=step.to;segments[j+3]=step.pixels
        })
        reply.path={pixels:path.pixels,segments}
      }
    }
    self.postMessage(reply,{transfer:reply.path?[reply.path.segments.buffer]:[]})
  }catch(error){
    self.postMessage({error:error instanceof Error?error.message:'路网暂不可用。'} satisfies WorkerReply)
  }
}
