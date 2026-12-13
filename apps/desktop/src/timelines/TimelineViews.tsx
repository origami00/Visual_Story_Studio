import { Icon } from '../Icons'
import { axisGroups, calendarName, coordinates, eventTitle, timelineName, worldName } from './model'
import { loopTypes, precisions, relationTypes, type EventTime, type Timeline, type TimelineEdit, type TimelineGraph } from './types'

interface Props {
  graph: TimelineGraph
  line?: Timeline
  edit: (action:TimelineEdit) => void
}
export type TimeView = 'facts'|'network'|'relations'|'transfers'|'loops'|'proof'

export function TimelineFacts({graph,line,edit}:Props) {
  if (!line) return <p className="tl-empty">在这个世界添加时间线，即可定位故事事件。</p>
  const times = graph.eventTimes.filter(t => t.timelineId === line.id)
  const {groups,uncertain} = axisGroups(times)
  const open = (eventTime: EventTime) => edit({kind:'putEventTime', eventTime})
  if (!times.length) return <p className="tl-empty">这条时间线还没有事件时间。</p>
  return <div className="tl-axes">{Array.from(groups,([id,group]) => {
    const min = group[0].start!
    const max = group.reduce((value,t) => Math.max(value,t.end ?? t.start!),min)
    const at = (value:number) => max === min ? 50 : 100 * ((value-min)/(max-min))
    return <section className="tl-axis" key={id ?? ''} aria-label={'坐标轴 · ' + calendarName(graph,id)}>
      <div className="tl-axis-head"><b>{calendarName(graph,id)}</b><span>{min} — {max}</span></div>
      {group.map(t => <button type="button" className="tl-position" key={t.id} onClick={() => open(t)}
        aria-label={'编辑事件时间 · ' + eventTitle(graph,t.eventId) + ' · ' + (t.localTimeLabel || coordinates(t))}>
        <span className="tl-mark-label"><strong>{eventTitle(graph,t.eventId)}</strong>{t.localTimeLabel && <small>{t.localTimeLabel}</small>}</span>
        <span className="tl-axis-rail" aria-hidden="true"><i style={{left:at(t.start!) + '%',width:(at(t.end ?? t.start!) - at(t.start!)) + '%'}}/></span>
        <span className="tl-axis-value">{coordinates(t)}</span>
      </button>)}</section>
  })}
    {uncertain.length > 0 && <section className="tl-unplaced"><h4>未定位于数值轴</h4>
      {uncertain.map(t => <button key={t.id} type="button" disabled={t.coordinateReadOnly} onClick={() => open(t)}
        aria-label={'编辑事件时间 · ' + eventTitle(graph,t.eventId) + ' · ' + (t.localTimeLabel || precisions[t.precision])}>
        <Icon name="clock" size={14}/><strong>{eventTitle(graph,t.eventId)}</strong><small>{precisions[t.precision]}</small>
        <span>{[t.localTimeLabel,t.coordinateReadOnly?'扩展历法 · 只读':coordinates(t),t.calendarId && calendarName(graph,t.calendarId)].filter(Boolean).join(' · ')}</span>
      </button>)}</section>}
  </div>
}

export function TimeRelations({graph,line,edit}: Props) {
  const relations = graph.timeRelations.filter(r => r.timelineId === null || r.timelineId === line?.id)
  if (!relations.length) return <p className="tl-empty">当前时间线与项目中还没有适用的时间关系。</p>
  return <div className="tl-edges">{relations.map(r => <button type="button" key={r.id} className="tl-edge"
    aria-label={'编辑时间关系 · ' + eventTitle(graph,r.sourceEventId) + ' ' + relationTypes[r.relationType] + ' ' + eventTitle(graph,r.targetEventId)}
    onClick={() => edit({kind:'putTimeRelation',relation:r})}>
    <span className="tl-edge-scope">{r.timelineId ? timelineName(graph,r.timelineId) : '全项目'}</span>
    <span className="tl-route"><b>{eventTitle(graph,r.sourceEventId)}</b>
      <span className="tl-route-verb">{relationTypes[r.relationType]}<Icon name="arrow" size={14}/></span>
      <b>{eventTitle(graph,r.targetEventId)}</b></span>{r.description && <small>{r.description}</small>}
  </button>)}</div>
}

export function TransferRoutes({graph,line,edit,locate}:Props & {locate:(id:string)=>void}) {
  const routes = graph.transfers.filter(t => t.sourceTimelineId === line?.id || t.targetTimelineId === line?.id)
  if (!routes.length) return <p className="tl-empty">这条时间线还没有转移路径。</p>
  return <div className="tl-routes">{routes.map(t => {
    function end(world:string,track:string,id:string|null) {
      const point = graph.eventTimes.find(p => p.id === id)
      return <button type="button" className="tl-stop" onClick={() => locate(track)}
        aria-label={'定位时间线 · ' + worldName(graph,world) + ' / ' + timelineName(graph,track)}>
        <small>{worldName(graph,world)}</small><b>{timelineName(graph,track)}</b>
        {point && <span>{point.localTimeLabel || coordinates(point) || precisions[point.precision]}</span>}</button>
    }
    return <div key={t.id} className="tl-trip"><div className="tl-trip-axis">
      {end(t.sourceWorldId,t.sourceTimelineId,t.sourceEventTimeId)}
      <span className="tl-arrow-link"><Icon name="arrow"/></span>
      {end(t.targetWorldId,t.targetTimelineId,t.targetEventTimeId)}</div>
      <div className="tl-trip-info"><span>{t.transferType} · 触发事件 {eventTitle(graph,t.triggerEventId)}</span>
        <button type="button" className="ev-text-action" onClick={() => edit({kind:'putTransfer',transfer:t})}
          aria-label={'编辑转移路径 · ' + t.transferType}><Icon name="pen" size={14}/>编辑路径</button></div>
      {t.description && <p>{t.description}</p>}
    </div>
  })}</div>
}

export function Loops({graph,edit}:Props) {
  if (!graph.loops.length) return <p className="tl-empty">项目还没有显式闭环。</p>
  return <div className="tl-loops">{graph.loops.map(loop => <div className="tl-loop" key={loop.id}>
    <div className="ev-heading"><h4><Icon name="refresh" size={14}/>{loop.name}</h4>
      <button type="button" className="ev-text-action" onClick={() => edit({kind:'putLoop',loop})}
        aria-label={'编辑闭环 · ' + loop.name}><Icon name="pen" size={14}/>编辑闭环</button></div>
    <small>{loopTypes[loop.loopType]}</small>{loop.description && <p>{loop.description}</p>}
    {loop.events.length ? <ol aria-label="闭环参与顺序">{loop.events.map((member,i) => <li key={i}>
      <span>{i+1}</span><div><b>{eventTitle(graph,member.eventId)}</b><small>{member.role}</small></div></li>)}</ol> :
      <p className="ev-hint">尚未添加参与事件。</p>}
  </div>)}</div>
}
