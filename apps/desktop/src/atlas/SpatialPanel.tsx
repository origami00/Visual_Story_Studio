import { useMemo, useState } from 'react'
import type { Vertex } from '../maps/api'
import { featureNames, type Feature } from './api'
import { analyzePair, type Contact } from './spatial'

const relations = {
  cross:'轮廓相交', touch:'轮廓接触', overlap:'存在重合线段',
  contains:'当前对象包含比较对象', within:'当前对象位于比较对象内', apart:'对象分离',
}
const contactNames: Record<Contact['kind'],string> = {cross:'交点',touch:'接触点',overlap:'重合段中点'}
const coordinate = ([x,y]:Vertex)=>'X '+x.toFixed(6)+' · Y '+y.toFixed(6)
const pixels=(value:number)=>value<.005 && value>0?'小于 0.01 像素':value.toFixed(2)+' 像素'

interface Props {
  current:Feature; features:Feature[]; image?:{width:number;height:number}
  onLocate:(point:Vertex,label:string)=>void
  onClear:()=>void
}

export function SpatialPanel({current,features,image,onLocate,onClear}:Props){
  const [vertex,setVertex]=useState(0)
  const point=current.vertices[vertex]??current.vertices[0]
  const [comparison,setComparison]=useState('')
  const [limit,setLimit]=useState('2')
  const other=features.find(f=>f.id===comparison && f.id!==current.id&&!f.archived)
  const width=image?.width??0, height=image?.height??0
  const result=useMemo(()=>other?analyzePair(current,other,width,height):undefined,[current,other,width,height])
  const tolerance=Number(limit)
  const validTolerance=limit.trim()!==''&&Number.isFinite(tolerance)&&tolerance>=0&&tolerance<=Math.max(width,height)

  function locate(point:Vertex,label:string){
    return <button type="button" disabled={!image} title={coordinate(point)} aria-label={'在图面定位'+label}
      onClick={()=>onLocate(point,label)}>{label}</button>
  }
  return <>
    <div className="atlas-locate">
      <label>对象顶点<select aria-label="定位对象顶点" value={point===current.vertices[vertex]?vertex:0}
        onChange={event=>setVertex(Number(event.target.value))}>
        {current.vertices.map((v,i)=><option key={i} value={i}>{i+1} · {coordinate(v)}</option>)}
      </select></label>
      {point&&locate(point,'顶点 '+(current.vertices.indexOf(point)+1))}
    </div>
    <details className="atlas-analysis">
    <summary>跨对象空间分析</summary>
    <div className="atlas-analysis-body">
      <label>比较对象<select aria-label="空间比较对象" value={other?.id??''} onChange={e=>{setComparison(e.target.value);onClear()}}>
        <option value="">选择同图册对象</option>
        {features.filter(f=>!f.archived&&f.id!==current.id).map(f=>
          <option key={f.id} value={f.id}>{f.name} · {featureNames[f.featureType]}</option>)}
      </select></label>
      {other&&!image&&<p>读取固定底图尺寸后可测量像素距离。</p>}
      {other&&result&&<>
        <h3>{relations[result.relation]}</h3>
        <p>轮廓最短距离 <strong>{pixels(result.nearest.distance)}</strong></p>
        {result.contacts.length>0?<ul aria-label="交点与重合段">
          {result.contacts.map((hit,i)=><li key={i}>{locate(hit.point,contactNames[hit.kind]+' '+(i+1))}
            <small>{coordinate(hit.point)}</small></li>)}
        </ul>:<div className="atlas-analysis-points">
          {locate(result.nearest.from,'当前对象最近点')}{locate(result.nearest.to,'比较对象最近点')}
        </div>}
        {result.truncated&&<p>显示前 24 个位置。</p>}
        {result.ends.length>0&&<>
          <h3>端点连续性</h3>
          <label>近接阈值（像素）<input type="number" min="0" max={Math.max(width,height)} step="any"
            value={limit} aria-label="端点近接阈值" onChange={e=>setLimit(e.target.value)}/></label>
          {!validTolerance&&<p role="status">阈值可取 0 到 {Math.max(width,height)}。</p>}
          <ul aria-label="端点连续性诊断">
            {result.ends.map(({side,end,gap})=>{
              const source=side==='first'?current:other
              const title=source.name+' · '+(end==='start'?'起点':'终点')
              const status=gap.distance<=1e-7?'相接':validTolerance&&gap.distance<=tolerance?'近接，有间隙':'未相接'
              return <li key={side+end}>{locate(gap.from,title)}<span>{status} · {pixels(gap.distance)}</span></li>
            })}
          </ul>
        </>}
      </>}
    </div>
  </details></>
}
