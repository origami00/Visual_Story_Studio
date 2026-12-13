import {useState} from 'react'
import type {Vertex} from '../maps/api'
import type {Feature} from './api'
import {analyzeRivers,type RiverReport} from './riverNetwork'

export function RiverPanel({features,image,onLocate}:{
  features:Feature[]
  image?:{width:number;height:number}
  onLocate:(id:string,point:Vertex,label:string)=>void
}) {
  const [threshold,setThreshold]=useState('2')
  const [query,setQuery]=useState('')
  const [ordered,setOrdered]=useState(false)
  const [report,setReport]=useState<RiverReport>()
  const [error,setError]=useState('')
  const limit=image?Math.max(image.width,image.height):0
  const tolerance=Number(threshold)
  const valid=threshold.trim()!==''&&Number.isFinite(tolerance)&&tolerance>=0&&tolerance<=limit
  const names=new Map(features.map(feature=>[feature.id,feature.name]))
  function clear() {setReport(undefined);setError('')}
  function analyze() {
    if(!ordered||!image||!valid)return
    const filter=query.trim().toLocaleLowerCase()
    const rivers=features.filter(feature=>feature.featureType==='river'&&!feature.archived&&feature.name.toLocaleLowerCase().includes(filter))
    const lakes=features.filter(feature=>feature.featureType==='lake'&&!feature.archived)
    clear()
    try{setReport(analyzeRivers(rivers,lakes,image,tolerance))}
    catch(cause){setError(cause instanceof Error?cause.message:'当前河网无法分析。')}
  }
  return <details className="atlas-analysis">
    <summary>河网与出水口分析</summary>
    <div className="atlas-analysis-body">
      <p>用固定底图的像素距离寻找汇入口。交叉线要有端点近接才会纳入分析。距离相差至多 0.01 像素的候选需要逐一核对。</p>
      <label className="map-inline"><input type="checkbox" checked={ordered}
        onChange={event=>{setOrdered(event.target.checked);clear()}}/>按河线顶点顺序假定水流方向</label>
      <label>河流名称筛选<input value={query} onChange={event=>{setQuery(event.target.value);clear()}}/></label>
      <label>汇入口近接阈值（像素）<input type="number" min="0" max={limit} step="any"
        value={threshold} onChange={event=>{setThreshold(event.target.value);clear()}}/></label>
      <button type="button" disabled={!image||!ordered||!valid} onClick={analyze}>分析河网</button>
      {error&&<p role="alert">{error}</p>}
      {report&&<>
        <p role="status">{report.riverCount} 条河流 · {report.links.length} 个推定汇入口 · {report.outlets.length} 组出水口</p>
        {!!report.links.length&&<ul aria-label="推定汇入口">{report.links.map(({from,to})=><li key={from.river.id}>
          <span>{from.river.name} → {to.river.name} · 间隙 {to.gap.toFixed(2)} 像素</span>
          <button type="button" aria-label={'在图面定位'+from.river.name+'的汇入口'}
            onClick={()=>onLocate(from.river.id,from.point,'推定汇入口')}>定位</button>
        </li>)}</ul>}
        {!!report.outlets.length&&<ul aria-label="按出水口分组">{report.outlets.map(({mouth,lake,riverIds,lengthPx})=>
          <li key={lake?.id??mouth.river.id}><div>
            <strong>{lake?'汇入湖泊 · '+lake.name:'未标定去向 · '+mouth.river.name+' 的末端'}</strong>
            <p>{riverIds.map(id=>names.get(id)).join('、')} · 河线合计 {lengthPx.toFixed(2)} 像素</p></div>
            <button type="button" aria-label={'在图面定位'+mouth.river.name+'的出水口'}
              onClick={()=>onLocate(mouth.river.id,mouth.point,'出水口')}>定位</button>
          </li>)}</ul>}
        {!!report.ambiguous.length&&<ul aria-label="待核对的汇入口">{report.ambiguous.map(({from,candidates})=><li key={from.river.id}>
          <span>{from.river.name} 末端与 {candidates.map(candidate=>candidate.river.name).join('、')} 近接，去向待定。</span>
        </li>)}</ul>}
        {report.cycles.map(cycle=><p key={cycle.join(',')}>循环待核对 · {cycle.map(id=>names.get(id)).join('、')}</p>)}
        {!!report.unresolved.length&&<p>无法确定出水口 · {report.unresolved.map(id=>names.get(id)).join('、')}</p>}
        <p>分组依据河线与湖泊轮廓。分水岭形状、水量、湖泊外流和真实距离需要另行提供数据。</p>
      </>}
    </div>
  </details>
}
