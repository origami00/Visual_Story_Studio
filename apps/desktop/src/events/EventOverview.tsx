import { useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { Icon } from '../Icons'
import { overviewLayout, nodeWidth, nodeHeight } from './overviewLayout'
import type { EventRelation, StoryEvent } from './types'

interface Props {
  events: Map<string, StoryEvent>
  relations: EventRelation[]
  selected: string
  onSelect: (id: string) => void
  onEdit: (r: EventRelation) => void
}
function onActivate(e: KeyboardEvent, action: () => void) {
  if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); action() }
}
function shorten(text: string, max: number) {
  const characters = Array.from(text)
  return characters.length > max ? characters.slice(0, max - 1).join('') + '…' : text
}

export function EventOverview({events, relations, selected, onSelect, onEdit}: Props) {
  const {positions, edges, width, height} = useMemo(() => overviewLayout(events, relations), [events,relations])
  const arrow = 'ev-arrow-' + useId().replace(/[^a-zA-Z0-9_-]/g,'')
  const frame = useRef<HTMLDivElement>(null)
  const [bounds, setBounds] = useState({width: 600, height: 300})
  const [zoom, setZoom] = useState<number | null>(null)
  const fit = Math.min(1, bounds.width / width, bounds.height / height)
  const scale = zoom ?? fit
  useLayoutEffect(() => {
    const el = frame.current!
    const measure = () => setBounds({width: el.clientWidth - 2, height: el.clientHeight - 2})
    const observer = new ResizeObserver(measure)
    observer.observe(el)
    measure()
    return () => observer.disconnect()
  }, [])
  return <div className="ev-overview">
    <div className="ev-overview-frame" tabIndex={0} aria-label="全项目有向图" role="region" ref={frame}>
      <svg viewBox={`0 0 ${width} ${height}`} width={width * scale} height={height * scale}
        role="group" aria-label="事件及有向关系">
        <defs><marker id={arrow} viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto">
          <path d="M0 0 L10 5 L0 10 Z" fill="var(--ring)"/></marker></defs>
        {edges.map(({relation:r, path}) => {
          const label = events.get(r.sourceEventId)!.title + ' → ' + events.get(r.targetEventId)!.title
          return <g key={r.id} className="ev-overview-edge" role="button" aria-label={'图中关系 · ' + label}
            tabIndex={0} onClick={() => onEdit(r)} onKeyDown={e => onActivate(e, () => onEdit(r))}>
            <title>{label}</title>
            <path className="ev-hit" d={path}/>
            <path className="ev-visible-edge" d={path} strokeDasharray={r.isCanonical ? undefined : '5 4'} markerEnd={`url(#${arrow})`}/>
          </g>
        })}
        {Array.from(positions, ([id,p]) => {
          const event = events.get(id)!
          return <g key={id} className="ev-overview-node" transform={`translate(${p.x},${p.y})`}
            role="button" aria-label={'图中事件 · ' + event.title} aria-pressed={id === selected} tabIndex={0}
            onClick={() => onSelect(id)} onKeyDown={e => onActivate(e, () => onSelect(id))}>
            <title>{event.title}</title><rect x={-nodeWidth/2} y={-nodeHeight/2} width={nodeWidth} height={nodeHeight} rx="5"/>
            <text x={-nodeWidth/2 + 8} y="-5" className="ev-svg-category">{shorten(event.eventCategory,10)}</text>
            <text x={-nodeWidth/2 + 8} y="12">{shorten(event.title,8)}</text>
          </g>
        })}
      </svg>
    </div>
    <div className="ev-zoom"><span>箭头指向终点{relations.some(r => !r.isCanonical) && ' · 虚线表示推测'}</span>
      <button type="button" aria-label="缩小全图" disabled={scale <= .08}
        onClick={() => setZoom(Math.max(.08,scale/1.4))}><Icon name="minus" size={14}/></button>
      <small>{Math.round(scale * 100)}%</small>
      <button type="button" aria-label="放大全图" disabled={scale >= 3}
        onClick={() => setZoom(Math.min(3,scale * 1.4))}><Icon name="plus" size={14}/></button>
      <button type="button" aria-label="全图适应视口" onClick={() => setZoom(null)}><Icon name="fit" size={14}/></button>
    </div>
  </div>
}
