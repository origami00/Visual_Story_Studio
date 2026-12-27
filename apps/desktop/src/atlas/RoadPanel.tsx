import {useLayoutEffect,useRef,useState} from 'react'
import type {Feature} from './api'
import type {Vertex} from '../maps/api'
import roadWorkerUrl from './roadNetwork.worker.ts?worker&url'
import {packRoads,routePoints,pixelText,type Choice,type ComponentSummary,type CompactPath,type LocatedStop,type RoadQuery,type WorkerReply} from './roadAnalysis'

const empty:Choice={id:'',index:0}
function StopPicker({name,roads,value,onChange}:{name:string;roads:Feature[];value:Choice;onChange:(v:Choice)=>void}){
  const road=roads.find(r=>r.id===value.id)
  const [query,setQuery]=useState(''),[page,setPage]=useState(0)
  const limit=96
  const matches=roads.length<=limit?roads:roads.filter(r=>r.name.includes(query)||r.id.includes(query))
  const options=matches.slice(page*limit,(page+1)*limit)
  if(road&&!options.includes(road))options.unshift(road)
  return <div className="atlas-road-choice">
    {roads.length>limit&&<div className="atlas-road-search">
      <label>{name}道路筛选<input aria-label={name+'道路筛选'} placeholder="道路名称或编号" value={query}
        onChange={e=>{setQuery(e.target.value);setPage(0)}}/></label>
      <div>{matches.length} 条匹配道路
        <button type="button" disabled={!page} onClick={()=>setPage(n=>n-1)}>上一页</button>
        <button type="button" disabled={(page+1)*limit>=matches.length} onClick={()=>setPage(n=>n+1)}>下一页</button>
      </div>
    </div>}
    <label>{name}道路<select aria-label={name+'道路'} value={value.id} onChange={e=>onChange({id:e.target.value,index:0})}>
      <option value="">选择道路</option>
      {options.map(r=><option key={r.id} value={r.id}>{r.name} · v{r.revision} · {r.id.slice(-8)}</option>)}
    </select></label>
    <label>{name}顶点<select aria-label={name+'顶点'} value={value.index} disabled={!road} onChange={e=>onChange({...value,index:Number(e.target.value)})}>
      {road?.vertices.map(([x,y],index)=><option key={index} value={index}>{index+1} · ({x}, {y})</option>)}
    </select></label>
  </div>
}

export function RoadPanel({features,atlasId,image,obsolete,busy,verify,onPath,onLocate}:{
  features:Feature[];atlasId:string;image?:{width:number;height:number};obsolete:boolean;busy:boolean
  verify:()=>Promise<boolean>;onPath:(points:Vertex[])=>void;onLocate:(source:LocatedStop,label:string)=>void
}){
  const [open,setOpen]=useState(false)
  const [from,setFrom]=useState<Choice>(empty),[to,setTo]=useState<Choice>(empty)
  const [groups,setGroups]=useState<ComponentSummary[]>()
  const [disconnected,setDisconnected]=useState<[number,number]>()
  const [path,setPath]=useState<CompactPath|null>(),[error,setError]=useState('')
  const [stepCount,setStepCount]=useState(24),[groupCount,setGroupCount]=useState(12)
  const [calculating,setCalculating]=useState(false)
  const generation=useRef(0),worker=useRef<Worker|null>(null),running=useRef(false)
  const roads=open?features.filter(f=>!f.archived&&f.featureType==='road'&&f.atlasId===atlasId):[]
  const ready=!!image&&!obsolete&&!busy
  function release(){
    worker.current?.terminate();worker.current=null
  }
  useLayoutEffect(()=>()=>{generation.current++;release()},[])
  function clear(){
    generation.current++
    if(running.current)release()
    running.current=false;setCalculating(false);setPath(undefined);setDisconnected(undefined);onPath([]);setError('');setStepCount(24)
  }
  async function read(route:boolean){
    clear();setGroupCount(12)
    if(!ready||!image)return
    const token=generation.current
    function failed(message:string){
      if(token!==generation.current)return
      release();running.current=false;setGroups(undefined);setCalculating(false);setError(message)
    }
    try {
      running.current=true;setCalculating(true)
      const query:RoadQuery={stops:route?[from,to]:undefined}
      if(!worker.current){
        query.input=await packRoads(roads,atlasId,image,()=>token===generation.current)
        if(token!==generation.current)return
        worker.current=new Worker(roadWorkerUrl,{type:'module'})
      }
      worker.current.onerror=e=>{e.preventDefault();failed('路网计算未能完成，请重试。')}
      worker.current.onmessage=async({data}:MessageEvent<WorkerReply>)=>{
        if(token!==generation.current)return
        if('error' in data){failed(data.error);return}
        try{
          const valid=await verify()
          if(token!==generation.current)return
          if(valid){
            if(data.groups)setGroups(data.groups)
            setDisconnected(data.disconnected);setPath(data.path)
            if(data.path)onPath(routePoints(roads,from,data.path))
          }else{release();setGroups(undefined)}
          running.current=false;setCalculating(false)
        }catch{failed('图面或道路资料已变化，请重新核对。')}
      }
      worker.current.postMessage(query,query.input?[query.input.coordinates.buffer]:[])
    }catch(cause){failed(cause instanceof Error?cause.message:'路网暂不可用。')}
  }
  async function locate(source:LocatedStop,label:string){
    const token=generation.current
    if(!ready||running.current)return
    const valid=await verify()
    if(token!==generation.current)return
    if(valid)onLocate(source,label)
    else {clear();setGroups(undefined)}
  }
  return <details className="atlas-analysis" onToggle={e=>{
    const visible=e.currentTarget.open;setOpen(visible)
    if(!visible){clear();release();setGroups(undefined)}
  }}>
    <summary>道路路径与连通性</summary>
    {open&&<div className="atlas-analysis-body">
      <p>在全部已保存道路上双向量距。只有坐标完全相同的顶点相连；在线段中间交叉或靠近的道路各自独立。</p>
      {obsolete?<p role="status">来源地图已换图。请选择固定到当前图片版本的图册重新分析。</p>:
        !image?<p role="status">正在等待可校验的固定底图。</p>:
        !roads.length?<p>当前图册尚未保存道路。</p>:<>
        <fieldset disabled={!ready||calculating} className="atlas-road-controls">
          <legend>沿路量距</legend>
          <StopPicker name="起点" roads={roads} value={from} onChange={v=>{clear();setFrom(v)}}/>
          <StopPicker name="终点" roads={roads} value={to} onChange={v=>{clear();setTo(v)}}/>
          <div className="map-form-actions">
            <button type="button" disabled={!from.id||!to.id} onClick={()=>void read(true)}>计算沿路最短路径</button>
            <button type="button" onClick={()=>void read(false)}>核对道路连通性</button>
          </div>
        </fieldset>
        {calculating&&<div role="status">正在核对道路网络… <button type="button" onClick={clear}>取消路网计算</button></div>}
        {error&&<p role="alert">{error}</p>}
        {path===null&&disconnected&&<section aria-label="断路定位">
          <p role="status">两点分属不同连通组，当前路网没有沿路路径。</p>
          {[from,to].map((stop,i)=>{
            const road=roads.find(r=>r.id===stop.id)!
            return <div key={i}>{i?'终点':'起点'} · 连通组 {disconnected[i]+1} · {road.name} · 顶点 {stop.index+1}
              <button type="button" disabled={!ready} onClick={()=>void locate({road,index:stop.index},i?'断路终点':'断路起点')}>
                定位断路{i?'终点':'起点'}</button></div>
          })}
        </section>}
        {path&&<section aria-label="最短路径结果">
          <h3>沿路最短路径</h3>
          <p role="status">{path.segments.length?path.segments.length/4+' 段':'起点与终点位于同一顶点'} · {pixelText(path.pixels)} 底图像素</p>
          <ol className="atlas-road-steps">{Array.from({length:Math.min(stepCount,path.segments.length/4)},(_,index)=>{
            const j=index*4,road=roads[path.segments[j]],start=path.segments[j+1],end=path.segments[j+2]
            return <li key={index}>
              <span>{road.name} · v{road.revision} · 顶点 {start+1} → {end+1} · {pixelText(path.segments[j+3])} 像素</span>
              <button type="button" disabled={!ready} aria-label={'定位路径第 '+(index+1)+' 段起点'}
                onClick={()=>void locate({road,index:start},'路径第 '+(index+1)+' 段起点')}>定位</button>
            </li>
          })}</ol>
          {path.segments.length/4>stepCount&&<button type="button" onClick={()=>setStepCount(n=>n+24)}>显示更多路径段</button>}
          <button type="button" disabled={!ready} onClick={()=>void locate({road:roads.find(r=>r.id===to.id)!,index:to.index},'路径终点')}>定位路径终点</button>
        </section>}
        {groups&&!calculating&&<section aria-label="道路连通组">
          <h3>{groups.length} 个连通组</h3>
          <p>每组内的道路可沿共享顶点到达。单向延伸的端点可用于核对断路或道路尽头。</p>
          {groups.slice(0,groupCount).map((group,i)=><Group key={i} index={i} group={group} roads={roads} ready={ready} locate={locate}/>)}
          {groups.length>groupCount&&<button type="button" onClick={()=>setGroupCount(n=>n+12)}>显示更多连通组</button>}
        </section>}
      </>}
    </div>}
  </details>
}

function Group({index,group,roads,ready,locate}:{index:number;group:ComponentSummary;roads:Feature[];ready:boolean;locate:(s:LocatedStop,label:string)=>Promise<void>}){
  const [count,setCount]=useState(12)
  return <details className="atlas-road-group"><summary>连通组 {index+1} · {group.roadIndices.length} 条道路 · {group.vertices} 个顶点 · {group.ends.length} 个端点</summary>
    <ul aria-label={'连通组 '+(index+1)+' 来源'}>{group.roadIndices.slice(0,count).map(i=>roads[i]).map(road=><li key={road.id}>
      <span>{road.name} · v{road.revision}</span>
      <button type="button" disabled={!ready} aria-label={'定位连通组道路 '+road.name}
        onClick={()=>void locate({road,index:0},'道路来源')}>定位道路</button>
    </li>)}</ul>
    <ul aria-label={'连通组 '+(index+1)+' 端点'}>{group.ends.slice(0,count).map(([i,index])=>({road:roads[i],index})).map(s=><li key={s.road.id+':'+s.index}>
      <span>{s.road.name} · 顶点 {s.index+1}</span>
      <button type="button" disabled={!ready} onClick={()=>void locate(s,'路网端点')}>定位端点</button>
    </li>)}</ul>
    {Math.max(group.roadIndices.length,group.ends.length)>count&&<button type="button" onClick={()=>setCount(n=>n+12)}>显示更多来源与端点</button>}
  </details>
}
