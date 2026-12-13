import { useId } from 'react'
import type { CurveAnalysis,CurveDefinition,CurveSeries } from './curveApi'
import { curveGeometry,curveNumber,sampleX } from './geometry'

export interface ChartProps {definition:CurveDefinition;series:CurveSeries;analysis:CurveAnalysis;compare?:CurveSeries;comparison?:CurveAnalysis}
interface Marker {nodeId:string;title:string;selected:boolean;lanes:boolean[]}
const lanes=['呈现','出场','状态','弧光']
export function CurveChart({definition,series,analysis,compare,comparison,markers,onMarker,highlightNodeId}:ChartProps & {markers?:Marker[];onMarker?:(nodeId:string)=>void;highlightNodeId?:string}) {
  const title=useId(),description=useId()
  const lines=[{series,analysis,className:'primary'},...(compare&&comparison?[{series:compare,analysis:comparison,className:'comparison'}]:[])]
  return <figure className="curve-chart">
    <figcaption>{lines.map(line=><span key={line.series.id} className={line.className}>{line.series.name}</span>)}<small>{definition.name} · {curveNumber(definition.scaleMin)}—{curveNumber(definition.scaleMax)}</small></figcaption>
    <svg viewBox={markers?"0 0 700 360":"0 0 700 280"} role="img" aria-labelledby={`${title} ${description}`}>
      <title id={title}>{definition.name}走势：{lines.map(line=>line.series.name).join('与')}</title>
      <desc id={description}>横轴为父节点直接子节点的叙事顺序。缺失评分和过期派生值留空，不补零、不跨缺口连线。人工锁定值以方框标出，关键转折点以菱形标出。{highlightNodeId&&'竖线按真实节点标记共同对读位置。'}{markers&&'下方四行按相同横轴标记呈现、出场、状态事实和作品弧光参照。可通过证据采样节点选择记录。'}</desc>
      {[0,.25,.5,.75,1].map(ratio=><g key={ratio}><line x1={55} y1={235-ratio*205} x2={645} y2={235-ratio*205} className="curve-grid"/>
        <text x={47} y={239-ratio*205} textAnchor="end">{curveNumber(definition.scaleMin*(1-ratio)+definition.scaleMax*ratio)}</text></g>)}
      {highlightNodeId&&analysis.samples.some(s=>s.nodeId===highlightNodeId)&&<line data-curve-cursor={highlightNodeId} className="curve-evidence-guide"
        x1={sampleX(analysis.samples.findIndex(s=>s.nodeId===highlightNodeId),analysis.samples.length)} x2={sampleX(analysis.samples.findIndex(s=>s.nodeId===highlightNodeId),analysis.samples.length)} y1={26} y2={245}/>}
      {markers?.map((m,i)=>m.selected&&<line className="curve-evidence-guide" key={m.nodeId}
        x1={sampleX(i,markers.length)} x2={sampleX(i,markers.length)} y1={26} y2={345}/>)}
      {lines.map(line=>{const geometry=curveGeometry(line.analysis,definition.scaleMin,definition.scaleMax);return <g key={line.series.id} className={line.className}>
        {geometry.segments.map((segment,index)=><polyline key={index} points={segment.map(point=>`${point.x},${point.y}`).join(' ')} fill="none"/>)}
        {geometry.points.map(point=>point&&<g key={point.id}><title>{line.series.name} · {point.label}：{curveNumber(point.value)}{point.locked?'（人工锁定）':''}</title>
          {point.turning?<polygon points={`${point.x},${point.y-6} ${point.x+6},${point.y} ${point.x},${point.y+6} ${point.x-6},${point.y}`}/>:<circle cx={point.x} cy={point.y} r={4}/>}
          {point.locked&&<rect x={point.x-8} y={point.y-8} width={16} height={16} fill="none"/>}
        </g>)}
      </g>})}
      <text x={55} y={265}>首个节点</text><text x={645} y={265} textAnchor="end">末个节点</text>
      {markers && <g className="curve-evidence-lanes">
        {lanes.map((label,j)=><g key={label}><text x={47} y={285+j*18} textAnchor="end">{label}</text>
          <line x1={55} x2={645} y1={281+j*18} y2={281+j*18}/></g>)}
        {markers.map((m,i)=><g key={m.nodeId} data-sample-node-id={m.nodeId} onClick={()=>onMarker?.(m.nodeId)}>
          <title>{m.title} · {lanes.filter((_,j)=>m.lanes[j]).join('、')||'无匹配证据'}</title>
          <rect className="curve-evidence-hit" x={sampleX(i,markers.length)-Math.min(9,295/Math.max(1,markers.length))} y={270} width={Math.min(18,590/Math.max(1,markers.length))} height={78}/>
          {m.lanes.map((present,j)=>present&&<circle key={j} data-lane={j} cx={sampleX(i,markers.length)} cy={281+j*18} r={4.5}/>)}
        </g>)}
      </g>}
    </svg>
    <p>缺失值和过期派生值留空；本图叠线限定同一父节点、同一指标，跨图保留各自量表。</p>
  </figure>
}
