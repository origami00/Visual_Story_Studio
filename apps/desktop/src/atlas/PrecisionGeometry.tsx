import {useEffect,useMemo,useState} from 'react'
import type {Vertex} from '../maps/api'
import {featureNames,type Feature,type FeatureFields} from './api'
import {edgeCount,insertOnEdge,snapChoices,snapIssue,type Size} from './geometryEdit'

interface Props {
  fields:FeatureFields;vertex:number;targets:Feature[];size?:Size;imageVersion:string;disabled:boolean
  guide:(p:Vertex|undefined)=>void
  update:(vertices:Vertex[],index:number)=>void
  verify:(target:Feature)=>Promise<boolean>
}
const formatPoint=(p:Vertex)=>'X '+p[0].toFixed(7)+' · Y '+p[1].toFixed(7)
export function PrecisionGeometry({fields,vertex,targets,size,imageVersion,disabled,update,guide,verify}:Props){
  const [tool,setTool]=useState<'insert'|'snap'>('insert'),[edge,setEdge]=useState(0),[percent,setPercent]=useState('50')
  const [source,setSource]=useState(''),[mode,setMode]=useState<'vertex'|'edge'>('edge')
  const [tolerance,setTolerance]=useState('8'),[pick,setPick]=useState('')
  const [preview,setPreview]=useState(false)
  const target=targets.find(f=>f.id===source&&!f.archived)
  const edges=edgeCount(fields),segment=edge<edges?edge:0
  const insert=insertOnEdge(fields,segment,percent.trim()?Number(percent):NaN)
  const from=fields.vertices[vertex]
  const snaps=useMemo(()=>from&&target&&size?snapChoices(from,target,mode,size,tolerance.trim()?Number(tolerance):NaN):[],
    [from,target,mode,size,tolerance])
  const chosen=snaps.length===1?snaps[0]:snaps.find(c=>c.indices.join(',')===pick)
  const point=tool==='insert'?insert?.point:chosen?.point
  const issue=tool==='snap'&&point?snapIssue(fields,vertex,point):''
  const valid=!!point&&!issue
  function clear(){setPreview(false);guide(undefined)}
  useEffect(()=>{setPreview(false);guide(undefined);setPick('')},[fields.vertices,fields.featureType,vertex,source,mode,tolerance,guide])
  useEffect(()=>()=>guide(undefined),[guide])
  async function apply(){
    if(!preview||disabled||!valid)return
    if(tool==='insert'&&insert)update(insert.vertices,insert.index)
    if(tool==='snap'&&chosen&&target&&await verify(target))update(fields.vertices.map((v,i)=>i===vertex?chosen.point:v),vertex)
    clear()
  }
  return <details className="atlas-precision" onToggle={e=>{if(!e.currentTarget.open)clear()}}>
    <summary>精确几何编辑</summary>
    <fieldset disabled={disabled}><label>几何操作<select aria-label="几何操作" value={tool} onChange={e=>{clear();setTool(e.target.value as typeof tool)}}>
      <option value="insert">在线段中插点</option><option value="snap">吸附选中顶点</option></select></label>
    {tool==='insert'?<>
      <label>插点线段<select aria-label="插点线段" value={segment} onChange={e=>{clear();setEdge(Number(e.target.value))}}>
        {Array.from({length:edges},(_,i)=><option key={i} value={i}>顶点 {i+1} → {(i+1)%fields.vertices.length+1}</option>)}</select></label>
      <label>沿线段位置（%）<input aria-label="沿线段位置" type="number" value={percent} min={0} max={100} step="any" onChange={e=>{clear();setPercent(e.target.value)}}/></label>
      {!insert&&<p>需选择非零长度线段及 0 与 100 之间的位置，最多 512 个顶点。</p>}</>:
      <>{!from&&<p>先选择要移动的顶点。</p>}
      <label>吸附参照对象<select aria-label="吸附参照对象" value={source} onChange={e=>{clear();setSource(e.target.value)}}>
        <option value="">选择同图册对象</option>{targets.map(f=><option key={f.id} value={f.id}>{f.name} · {featureNames[f.featureType]} · v{f.revision}</option>)}</select></label>
      <label>吸附位置<select aria-label="吸附位置" value={mode} onChange={e=>{clear();setMode(e.target.value as typeof mode)}}>
        <option value="edge">轮廓线段最近点</option><option value="vertex">已有顶点</option></select></label>
      <label>阈值（底图像素）<input aria-label="吸附像素阈值" type="number" min={0} step="any" value={tolerance} onChange={e=>{clear();setTolerance(e.target.value)}}/></label>
      {from&&target&&!size&&<p>等待固定底图尺寸。</p>}
      {from&&target&&size&&!snaps.length&&<p>阈值内没有可吸附的位置。</p>}
      {snaps.length>1&&<label>近似等距候选<select aria-label="近似等距候选" value={pick} onChange={e=>{clear();setPick(e.target.value)}}>
        <option value="">选择吸附点</option>{snaps.map(c=><option key={c.indices.join(',')} value={c.indices.join(',')}>
          {mode==='edge'?'线段':'顶点'} {c.indices.map(i=>i+1).join('、')} · {formatPoint(c.point)}</option>)}</select></label>}
      {issue&&<p>{issue}</p>}</>}
    {!preview?<button type="button" disabled={!valid} onClick={()=>{if(point){guide(point);setPreview(true)}}}>预览{tool==='insert'?'插点':'吸附'}</button>:
      point&&<section aria-label="几何预览">
        {tool==='snap'&&chosen&&from&&target?<><p>移动顶点 {vertex+1} · {chosen.distance.toFixed(3)} 底图像素</p>
          <p>{formatPoint(from)} → {formatPoint(point)}</p><p>{target.name} · v{target.revision} · {mode==='edge'?'线段':'顶点'} {chosen.indices.map(i=>i+1).join('、')}</p>
          <details><summary>固定来源标识</summary><code>{target.id} / {imageVersion}</code></details></>:
          <p>在顶点 {segment+1} 后插入 · {formatPoint(point)}</p>}
        <button type="button" onClick={clear}>取消预览</button>
        <button type="button" disabled={!valid} onClick={()=>void apply()}>{tool==='snap'?'确认吸附':'确认插点'}</button></section>}
    </fieldset>
  </details>
}
