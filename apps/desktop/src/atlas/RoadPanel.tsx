import {useRef,useState} from 'react'
import type {Feature} from './api'
import type {Vertex} from '../maps/api'
import {buildRoadNetwork,shortestRoadPath,type RoadNetwork,type RoadPath,type RoadStop} from './roadNetwork'

interface Choice {id:string; index:number}
const empty:Choice={id:'',index:0}
function StopPicker({name,roads,value,onChange}:{name:string;roads:Feature[];value:Choice;onChange:(v:Choice)=>void}){
  const road=roads.find(r=>r.id===value.id)
  return <div className="atlas-road-choice">
    <label>{name}道路<select value={value.id} onChange={e=>onChange({id:e.target.value,index:0})}>
      <option value="">选择道路</option>
      {roads.map(r=><option key={r.id} value={r.id}>{r.name} · v{r.revision} · {r.id.slice(-8)}</option>)}
    </select></label>
    <label>{name}顶点<select value={value.index} disabled={!road} onChange={e=>onChange({...value,index:Number(e.target.value)})}>
      {road?.vertices.map(([x,y],index)=><option key={index} value={index}>{index+1} · ({x}, {y})</option>)}
    </select></label>
  </div>
}

export function RoadPanel({features,atlasId,image,obsolete,busy,verify,onPath,onLocate}:{
  features:Feature[];atlasId:string;image?:{width:number;height:number};obsolete:boolean;busy:boolean
  verify:()=>Promise<boolean>;onPath:(points:Vertex[])=>void;onLocate:(source:RoadStop,label:string)=>void
}){
  const [open,setOpen]=useState(false)
  const [from,setFrom]=useState<Choice>(empty),[to,setTo]=useState<Choice>(empty)
  const [network,setNetwork]=useState<RoadNetwork>()
  const [path,setPath]=useState<RoadPath|null>(),[error,setError]=useState('')
  const [stepCount,setStepCount]=useState(24),[groupCount,setGroupCount]=useState(12)
  const generation=useRef(0)
  const roads=open?features.filter(f=>!f.archived&&f.featureType==='road'&&f.atlasId===atlasId):[]
  const ready=!!image&&!obsolete&&!busy
  function clear(){
    generation.current++;setPath(undefined);onPath([]);setError('');setStepCount(24)
  }
  async function read(route:boolean){
    clear();setNetwork(undefined);setGroupCount(12)
    const token=generation.current
    if(!ready||!await verify()||token!==generation.current)return
    try {
      const graph=buildRoadNetwork(roads,atlasId,image)
      setNetwork(graph)
      if(!route)return
      const start=roads.find(r=>r.id===from.id),end=roads.find(r=>r.id===to.id)
      if(!start||!end)throw Error('请选择起点和终点道路。')
      const result=shortestRoadPath(graph,{road:start,index:from.index},{road:end,index:to.index})
      setPath(result);onPath(result?.points??[])
    }catch(cause){setError(cause instanceof Error?cause.message:'路网暂不可用。')}
  }
  async function locate(source:RoadStop,label:string){
    const token=generation.current
    if(!ready)return
    const valid=await verify()
    if(token!==generation.current)return
    if(valid)onLocate(source,label)
    else {clear();setNetwork(undefined)}
  }
  return <details className="atlas-analysis" onToggle={e=>{
    const visible=e.currentTarget.open;setOpen(visible)
    if(!visible){clear();setNetwork(undefined)}
  }}>
    <summary>道路路径与连通性</summary>
    {open&&<div className="atlas-analysis-body">
      <p>在全部已保存道路上双向量距。只有坐标完全相同的顶点相连；在线段中间交叉或靠近的道路各自独立。</p>
      {obsolete?<p role="status">来源地图已换图。请选择固定到当前图片版本的图册重新分析。</p>:
        !image?<p role="status">正在等待可校验的固定底图。</p>:
        !roads.length?<p>当前图册尚未保存道路。</p>:<>
        <fieldset disabled={!ready} className="atlas-road-controls">
          <legend>沿路量距</legend>
          <StopPicker name="起点" roads={roads} value={from} onChange={v=>{clear();setFrom(v)}}/>
          <StopPicker name="终点" roads={roads} value={to} onChange={v=>{clear();setTo(v)}}/>
          <div className="map-form-actions">
            <button type="button" disabled={!from.id||!to.id} onClick={()=>void read(true)}>计算沿路最短路径</button>
            <button type="button" onClick={()=>void read(false)}>核对道路连通性</button>
          </div>
        </fieldset>
        {error&&<p role="alert">{error}</p>}
        {path===null&&<p role="status">两点分属不同连通组，当前路网没有沿路路径。</p>}
        {path&&<section aria-label="最短路径结果">
          <h3>沿路最短路径</h3>
          <p role="status">{path.steps.length?path.steps.length+' 段':'起点与终点位于同一顶点'} · {path.pixels.toFixed(2)} 底图像素</p>
          <ol className="atlas-road-steps">{path.steps.slice(0,stepCount).map((step,index)=><li key={index}>
            <span>{step.road.name} · v{step.road.revision} · 顶点 {step.from+1} → {step.to+1} · {step.pixels.toFixed(2)} 像素</span>
            <button type="button" disabled={!ready} aria-label={'定位路径第 '+(index+1)+' 段起点'}
              onClick={()=>void locate({road:step.road,index:step.from},'路径第 '+(index+1)+' 段起点')}>定位</button>
          </li>)}</ol>
          {path.steps.length>stepCount&&<button type="button" onClick={()=>setStepCount(n=>n+24)}>显示更多路径段</button>}
          <button type="button" disabled={!ready} onClick={()=>void locate({road:roads.find(r=>r.id===to.id)!,index:to.index},'路径终点')}>定位路径终点</button>
        </section>}
        {network&&<section aria-label="道路连通组">
          <h3>{network.groups.length} 个连通组</h3>
          <p>每组内的道路可沿共享顶点到达。单向延伸的端点可用于核对断路或道路尽头。</p>
          {network.groups.slice(0,groupCount).map((group,i)=><Group key={i} index={i} group={group} ready={ready} locate={locate}/>)}
          {network.groups.length>groupCount&&<button type="button" onClick={()=>setGroupCount(n=>n+12)}>显示更多连通组</button>}
        </section>}
      </>}
    </div>}
  </details>
}

function Group({index,group,ready,locate}:{index:number;group:RoadNetwork['groups'][number];ready:boolean;locate:(s:RoadStop,label:string)=>Promise<void>}){
  const [count,setCount]=useState(12)
  return <details className="atlas-road-group"><summary>连通组 {index+1} · {group.roads.length} 条道路 · {group.vertices} 个顶点 · {group.ends.length} 个端点</summary>
    <ul aria-label={'连通组 '+(index+1)+' 来源'}>{group.roads.slice(0,count).map(road=><li key={road.id}>
      <span>{road.name} · v{road.revision}</span>
      <button type="button" disabled={!ready} aria-label={'定位连通组道路 '+road.name}
        onClick={()=>void locate({road,index:0},'道路来源')}>定位道路</button>
    </li>)}</ul>
    <ul aria-label={'连通组 '+(index+1)+' 端点'}>{group.ends.slice(0,count).map(s=><li key={s.road.id+':'+s.index}>
      <span>{s.road.name} · 顶点 {s.index+1}</span>
      <button type="button" disabled={!ready} onClick={()=>void locate(s,'路网端点')}>定位端点</button>
    </li>)}</ul>
    {Math.max(group.roads.length,group.ends.length)>count&&<button type="button" onClick={()=>setCount(n=>n+12)}>显示更多来源与端点</button>}
  </details>
}
