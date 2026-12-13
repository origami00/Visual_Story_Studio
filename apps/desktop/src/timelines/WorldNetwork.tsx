import { useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { Icon } from '../Icons'
import { eventTitle, timelineName, worldName } from './model'
import { models, type Timeline, type TimelineEdit, type TimelineGraph } from './types'

const column = 224, row = 80, half = 68
const clip = (s:string,n:number) => Array.from(s).length > n ? Array.from(s).slice(0,n-1).join('') + '…' : s
const keyAction = (e:KeyboardEvent,act:()=>void) => {
  if (e.key === 'Enter' || e.key === ' ') { e.preventDefault();act() }
}
export function WorldNetwork({graph,selected,locate,edit}:{
  graph:TimelineGraph; selected?:string; locate:(id:string)=>void; edit:(value:TimelineEdit)=>void
}) {
  const frame = useRef<HTMLDivElement>(null)
  const arrow = 'tl-' + useId().replace(/[^a-zA-Z0-9_-]/g,'')
  const [scale,setScale] = useState<number|null>(null)
  const [bounds,setBounds] = useState({width:650,height:350})
  const {points,height} = useMemo(() => {
    const points = new Map<string,{x:number;y:number;line:Timeline}>()
    const perWorld = new Map<string,Timeline[]>()
    for (const line of graph.timelines) {
      const group = perWorld.get(line.worldId) ?? []
      group.push(line);perWorld.set(line.worldId,group)
    }
    let count = 1
    graph.worlds.forEach((w,i) => {
      const group = perWorld.get(w.id) ?? []
      count = Math.max(count,group.length)
      group.forEach((line,j) => points.set(line.id,{x:column*(i+.5),y:76+row*j,line}))
    })
    return {points,height:60+row*count}
  },[graph])
  const width = column * Math.max(1,graph.worlds.length)
  const fit = Math.min(1, bounds.width/width,bounds.height/height)
  const zoom = scale ?? fit
  useLayoutEffect(() => {
    const el = frame.current!
    const measure = () => setBounds({width:Math.max(1,el.clientWidth-2),height:Math.max(1,el.clientHeight-2)})
    const observer = new ResizeObserver(measure);observer.observe(el);measure()
    return () => observer.disconnect()
  }, [])
  function edge(key:string, path:string, label:string, transfer:boolean, activate:()=>void) {
    return <g key={key} className="tl-graph-edge" data-transfer={transfer} role="button" tabIndex={0} aria-label={label}
      onClick={activate} onKeyDown={e=>keyAction(e,activate)}><title>{label}</title><path className="tl-edge-hit" d={path}/>
      <path className="tl-edge-visible" d={path} markerEnd={`url(#${arrow}-${transfer})`}/></g>
  }
  // Separate multiple transfers between the same pair, including round trips.
  const pairCounts = new Map<string,number>()
  const pairKey = (a:string,b:string) => JSON.stringify([a,b].sort())
  graph.transfers.forEach(t => {
    const key = pairKey(t.sourceTimelineId,t.targetTimelineId);pairCounts.set(key,(pairCounts.get(key) ?? 0)+1)
  })
  const lanes = new Map<string,number>()
  return <div className="tl-world-graph"><div className="tl-network-frame" ref={frame} role="region" tabIndex={0} aria-label="世界网络图">
    <svg role="group" aria-label="世界、时间线和转移" viewBox={`0 0 ${width} ${height}`} width={width*zoom} height={height*zoom}>
      <defs>{[true,false].map(t=><marker key={String(t)} id={arrow+'-'+t} viewBox="0 0 10 10" refX="9" refY="5"
        markerWidth="6" markerHeight="6" orient="auto"><path d="M0 0L10 5L0 10Z" fill={t ? 'var(--green)' : 'var(--soft)'}/></marker>)}</defs>
      {graph.worlds.map((w,i)=><g key={w.id} aria-hidden="true">
        <rect className="tl-world-col" x={column*i+4} y="4" width={column-8} height={height-8} rx="5"/>
        <text className="tl-world-name" x={column*(i+.5)} y="29" textAnchor="middle">{clip(w.name,13)}</text>
      </g>)}
      {graph.timelines.map(t=>{
        const parent=t.parentTimelineId && points.get(t.parentTimelineId), child=points.get(t.id)
        if (!parent || !child) return null
        const x = child.x+half
        const path = `M ${x} ${parent.y} C ${x+38} ${parent.y} ${x+38} ${child.y} ${x} ${child.y}`
        return edge('branch-'+t.id,path,'编辑分支 · '+parent.line.name+' → '+t.name,false,()=>edit({kind:'putTimeline',timeline:t}))
      })}
      {graph.transfers.map(t=>{
        const a=points.get(t.sourceTimelineId),b=points.get(t.targetTimelineId)
        if (!a || !b) return null
        const key=pairKey(t.sourceTimelineId,t.targetTimelineId)
        const index=lanes.get(key) ?? 0
        lanes.set(key,index+1)
        const lane = (index - ((pairCounts.get(key) ?? 1)-1)/2)*14
        let path:string
        if (a === b) {
          path=`M ${a.x-18} ${a.y-21} C ${a.x-38} ${a.y-51-index*5} ${a.x+38} ${a.y-51-index*5} ${a.x+18} ${a.y-21}`
        } else if (a.x === b.x) {
          const x=a.x-half, side=Math.min(41,24+index*7)
          path=`M ${x} ${a.y} C ${x-side} ${a.y} ${x-side} ${b.y} ${x} ${b.y}`
        } else {
          const sign=b.x>a.x ? 1 : -1
          const sx=a.x+sign*half, tx=b.x-sign*half
          const middle=(sx+tx)/2
          path=`M ${sx} ${a.y} C ${middle} ${a.y+lane} ${middle} ${b.y+lane} ${tx} ${b.y}`
        }
        const label='编辑转移 · '+timelineName(graph,t.sourceTimelineId)+' → '+timelineName(graph,t.targetTimelineId)+' · '+eventTitle(graph,t.triggerEventId)
        return edge('transfer-'+t.id,path,label,true,()=>edit({kind:'putTransfer',transfer:t}))
      })}
      {Array.from(points,([id,p])=>{
        const label='定位图中时间线 · '+worldName(graph,p.line.worldId)+' / '+p.line.name
        return <g key={id} className="tl-world-node" transform={`translate(${p.x},${p.y})`}
          role="button" aria-label={label} aria-pressed={selected===id} tabIndex={0} onClick={()=>locate(id)}
          onKeyDown={e=>keyAction(e,()=>locate(id))}><title>{label}</title>
          <rect x={-half} y="-21" width={2*half} height="42" rx="5"/>
          <text x={-half+9} y="-4" className="tl-model">{models[p.line.timeModel]}</text>
          <text x={-half+9} y="13">{clip(p.line.name,8)}</text></g>
      })}</svg>
    </div><div className="ev-zoom"><span>实线 · 同世界分支　虚线 · 显式转移</span>
      <button type="button" disabled={zoom<=.1} aria-label="缩小网络" onClick={()=>setScale(Math.max(.1,zoom/1.4))}><Icon name="minus" size={14}/></button>
      <small>{Math.round(zoom*100)}%</small>
      <button type="button" disabled={zoom>=3} aria-label="放大网络" onClick={()=>setScale(Math.min(3,zoom*1.4))}><Icon name="plus" size={14}/></button>
      <button type="button" aria-label="适应全图" onClick={()=>setScale(null)}><Icon name="fit" size={14}/></button>
    </div></div>
}
