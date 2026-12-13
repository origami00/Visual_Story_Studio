import { useLayoutEffect, useRef, useState } from 'react'
import { EventOverview } from './EventOverview'
import { Icon } from '../Icons'
import { relationName, type EventRelation, type StoryEvent } from './types'
import { RelationTrace } from './RelationTrace'

interface Props {
  event: StoryEvent
  events: Map<string, StoryEvent>
  relations: EventRelation[]
  onSelect: (id: string) => void
  onEdit: (relation: EventRelation) => void
  onOpenTraceRecord: (r: EventRelation, current: () => boolean) => Promise<string>
  onAdd: () => void
  onEditEvent: () => void
}

export function EventNetwork({event, events, relations, onSelect, onEdit, onOpenTraceRecord, onAdd, onEditEvent}: Props) {
  const [view, setView] = useState<'direct' | 'overview' | 'trace'>('direct')
  const frame = useRef<HTMLDivElement>(null)
  const incoming = relations.filter(r => r.targetEventId === event.id)
  const outgoing = relations.filter(r => r.sourceEventId === event.id)
  const rows = Math.max(incoming.length, outgoing.length, 1)
  const rowHeight = 88
  const height = rows * rowHeight
  const center = height / 2
  const y = (index: number, count: number) => (height - count * rowHeight) / 2 + rowHeight * (index + .5)

  useLayoutEffect(() => {
    const el = frame.current
    if (el) {
      el.scrollLeft = (el.scrollWidth - el.clientWidth) / 2
      el.scrollTop = (el.scrollHeight - el.clientHeight) / 2
    }
  }, [event.id, rows, view])

  function side(edges: EventRelation[], inbound: boolean) {
    return edges.map((edge, i) => {
      const other = events.get(inbound ? edge.sourceEventId : edge.targetEventId)
      if (!other) return null
      return <div className={'ev-peer ' + (inbound ? 'ev-in' : 'ev-out')} key={edge.id}
        style={{top: y(i, edges.length)}} data-canonical={edge.isCanonical}>
        <button type="button" className="ev-peer-node" onClick={() => onSelect(other.id)}
          title={other.title} aria-label={'定位事件 · ' + other.title}>
          <small>{other.eventCategory}</small><strong>{other.title}</strong>
        </button>
        <button type="button" className="ev-edge-label" onClick={() => onEdit(edge)}
          title={edge.description || '编辑关系'}
          aria-label={'编辑关系 · ' + events.get(edge.sourceEventId)?.title + ' → ' + events.get(edge.targetEventId)?.title}>
          <Icon name="arrow" size={12}/>{relationName(edge.relationType)}
          {!edge.isCanonical && <span>推测</span>}
        </button>
      </div>
    })
  }

  function paths(edges: EventRelation[], inbound: boolean) {
    return edges.map((edge, i) => {
      const peer = y(i, edges.length)
      const d = inbound ? `M 24 ${peer} C 32 ${peer}, 31 ${center}, 38 ${center}`
        : `M 62 ${center} C 69 ${center}, 68 ${peer}, 76 ${peer}`
      return <path key={edge.id} d={d} vectorEffect="non-scaling-stroke"
        strokeDasharray={edge.isCanonical ? undefined : '4 4'} />
    })
  }

  return <section className="ev-network" aria-label="因果网络">
    <div className="ev-heading"><h3><Icon name="graph"/>因果网络</h3>
      <div className="ev-net-controls"><div className="ev-view-switch" role="group" aria-label="网络视图">
        <button type="button" aria-pressed={view === 'direct'} onClick={() => setView('direct')}>直接关系</button>
        <button type="button" aria-pressed={view === 'overview'} onClick={() => setView('overview')}>全图</button>
        <button type="button" aria-pressed={view === 'trace'} onClick={() => setView('trace')}>关系路径</button></div>
      <button type="button" className="ev-text-action" disabled={events.size < 2} onClick={onAdd}>
        <Icon name="link" size={14}/>连接事件</button></div></div>
    {view === 'trace' ? <RelationTrace key={event.id} event={event} events={events} relations={relations} onOpen={onOpenTraceRecord}/> :
      view === 'overview' ? <EventOverview events={events} relations={relations} selected={event.id} onSelect={onSelect} onEdit={onEdit}/> :
    <div className="ev-chart" ref={frame} tabIndex={0} role="region" aria-label="当前事件的直接关系">
      <div className="ev-diagram">
        <div className="ev-columns" aria-hidden="true"><span>上游事件 · {incoming.length}</span>
          <span>当前事件</span><span>下游事件 · {outgoing.length}</span></div>
        <div className="ev-plot" style={{height}}>
          <svg aria-hidden="true" className="ev-lines" viewBox={`0 0 100 ${height}`} preserveAspectRatio="none">
            {paths(incoming, true)}{paths(outgoing, false)}
          </svg>
          {incoming.length > 0 && <span aria-hidden="true" className="ev-arrowhead ev-in-tip" style={{top: center}}/>}
          {outgoing.map((r, i) => <span key={r.id} aria-hidden="true" className="ev-arrowhead ev-out-tip"
            style={{top: y(i, outgoing.length)}}/>)}
          {side(incoming, true)}
          <button type="button" className="ev-focal" style={{top: center}} onClick={onEditEvent}
            title={event.title} aria-label={'编辑当前事件 · ' + event.title}>
            <small><Icon name="pin" size={12}/>{event.eventCategory}</small><strong>{event.title}</strong></button>
          {side(outgoing, false)}
        </div>
      </div>
    </div>
    }
    {view === 'direct' && incoming.length + outgoing.length === 0 && <p className="ev-hint">
      {events.size < 2 ? '再创建一个事件，即可连接它们。' : '此事件还没有直接关系。可将它设为一条关系的起点或终点。'}
    </p>}
  </section>
}
