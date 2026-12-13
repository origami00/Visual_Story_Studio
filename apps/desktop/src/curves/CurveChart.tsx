import { useId } from 'react'
import type { CurveAnalysis,CurveDefinition,CurveSeries } from './curveApi'
import { curveGeometry,curveNumber } from './geometry'

export function CurveChart({definition,series,analysis,compare,comparison}:{definition:CurveDefinition;series:CurveSeries;analysis:CurveAnalysis;compare?:CurveSeries;comparison?:CurveAnalysis}) {
  const title=useId(),description=useId()
  const lines=[{series,analysis,className:'primary'},...(compare&&comparison?[{series:compare,analysis:comparison,className:'comparison'}]:[])]
  return <figure className="curve-chart">
    <figcaption>{lines.map(line=><span key={line.series.id} className={line.className}>{line.series.name}</span>)}<small>{definition.name} · {curveNumber(definition.scaleMin)}—{curveNumber(definition.scaleMax)}</small></figcaption>
    <svg viewBox="0 0 700 280" role="img" aria-labelledby={`${title} ${description}`}>
      <title id={title}>{definition.name}走势：{lines.map(line=>line.series.name).join('与')}</title>
      <desc id={description}>横轴为父节点直接子节点的叙事顺序。缺失评分和过期派生值留空，不补零、不跨缺口连线。人工锁定值以方框标出，关键转折点以菱形标出。</desc>
      {[0,.25,.5,.75,1].map(ratio=><g key={ratio}><line x1={55} y1={235-ratio*205} x2={645} y2={235-ratio*205} className="curve-grid"/>
        <text x={47} y={239-ratio*205} textAnchor="end">{curveNumber(definition.scaleMin*(1-ratio)+definition.scaleMax*ratio)}</text></g>)}
      {lines.map(line=>{const geometry=curveGeometry(line.analysis,definition.scaleMin,definition.scaleMax);return <g key={line.series.id} className={line.className}>
        {geometry.segments.map((segment,index)=><polyline key={index} points={segment.map(point=>`${point.x},${point.y}`).join(' ')} fill="none"/>)}
        {geometry.points.map(point=>point&&<g key={point.id}><title>{line.series.name} · {point.label}：{curveNumber(point.value)}{point.locked?'（人工锁定）':''}</title>
          {point.turning?<polygon points={`${point.x},${point.y-6} ${point.x+6},${point.y} ${point.x},${point.y+6} ${point.x-6},${point.y}`}/>:<circle cx={point.x} cy={point.y} r={4}/>}
          {point.locked&&<rect x={point.x-8} y={point.y-8} width={16} height={16} fill="none"/>}
        </g>)}
      </g>})}
      <text x={55} y={265}>首个节点</text><text x={645} y={265} textAnchor="end">末个节点</text>
    </svg>
    <p>缺失值和过期派生值留空；比较限定同一父节点、同一指标。</p>
  </figure>
}
