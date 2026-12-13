import { Icon } from '../Icons'
import {CalendarDefinitionFields} from './CalendarDefinitionFields'
import { calendarName, coordinates, descendants, worldName } from './model'
import { loopTypes, models, precisions, relationTypes, type EventTime, type TimelineEdit, type TimelineGraph } from './types'

type Option = {id: string; label: string}
const entries = (values: Record<string,string>) => Object.entries(values).map(([id,label]) => ({id,label}))
function Pick({label, value, options, change, empty, disabled}: {
  label: string; value: string | null; options: Option[]; change: (v: string) => void; empty?: string; disabled?: boolean
}) {
  return <label>{label}<select aria-label={label} value={value ?? ''} disabled={disabled} onChange={e => change(e.target.value)}>
    {empty && <option value="">{empty}</option>}{options.map(o => <option key={o.id} value={o.id}>{o.label}</option>)}</select></label>
}
function Text({label,value,change,multiline=false}: {label: string; value: string; change: (v:string) => void; multiline?: boolean}) {
  return <label>{label}{multiline ? <textarea aria-label={label} rows={3} value={value} onChange={e => change(e.target.value)}/> :
    <input aria-label={label} value={value} onChange={e => change(e.target.value)}/>}</label>
}
function Coordinate({label,value,change}: {label:string; value:number|null; change:(v:number|null)=>void}) {
  return <label>{label}<input aria-label={label} type="number" step="1" value={value ?? ''}
    onChange={e => change(e.target.value === '' ? null : Number(e.target.value))}/></label>
}

export function TimelineFields({draft, set, graph, existing}: {
  draft: TimelineEdit; set: (edit: TimelineEdit) => void; graph: TimelineGraph; existing:boolean
}) {
  const worlds = graph.worlds.map(w => ({id:w.id,label:w.name}))
  const events = graph.events.map(e => ({id:e.id,label:e.title}))
  const tracks = graph.timelines.map(t => ({id:t.id,label:worldName(graph,t.worldId) + ' / ' + t.name}))
  const inWorld = (worldId: string) => graph.timelines.filter(t => t.worldId === worldId).map(t => ({id:t.id,label:t.name}))
  const eventTimes = (timelineId:string, eventId:string) => graph.eventTimes.filter(t => t.timelineId === timelineId && t.eventId === eventId)
    .map(t => ({id:t.id,label:[t.localTimeLabel || precisions[t.precision],coordinates(t),calendarName(graph,t.calendarId)].filter(Boolean).join(' · ')}))

  switch (draft.kind) {
    case 'putCalendar': return <CalendarDefinitionFields calendar={draft.calendar} calendars={graph.calendars??[]} worlds={graph.worlds}
      used={graph.eventTimes.some(t=>t.calendarId===draft.calendar.id)} set={calendar=>set({kind:'putCalendar',calendar})}/>
    case 'putTemporalRule': {
      const r=draft.rule,patch=(v:Partial<typeof r>)=>set({...draft,rule:{...r,...v}})
      return <>
        <Text label="规则名称" value={r.name} change={name=>patch({name})}/>
        <Pick label="规则范围" value={r.scope} options={entries({project:'项目',world:'世界',timeline:'时间线'})} change={val=>{
          const scope=val as typeof r.scope
          patch({scope,worldId:scope==='world'?worlds[0]?.id??null:null,lineId:scope==='timeline'?tracks[0]?.id??null:null})
        }}/>
        {r.scope==='world'&&<Pick label="适用世界" value={r.worldId} options={worlds} change={worldId=>patch({worldId})}/>}
        {r.scope==='timeline'&&<Pick label="适用时间线" value={r.lineId} options={tracks} change={lineId=>patch({lineId})}/>}
        <div className="ev-field-pair"><Pick label="规则状态" value={r.status} options={entries({draft:'草稿',active:'生效',unresolved:'待确定',archived:'归档'})} change={v=>patch({status:v as typeof r.status})}/>
        <label>规则优先级<input type="number" step="1" value={r.priority} onChange={e=>patch({priority:Number(e.target.value)})}/></label></div>
        <Text label="规则说明" value={r.description} change={description=>patch({description})} multiline/>
        <details><summary>结构化条件与结果</summary>
          <Text label="条件 JSON 对象" value={r.conditions} change={conditions=>patch({conditions})} multiline/>
          <Text label="结果 JSON 对象" value={r.consequences} change={consequences=>patch({consequences})} multiline/></details>
      </>
    }
    case 'putTimeline': {
      const t = draft.timeline
      const patch = (v:Partial<typeof t>) => set({...draft,timeline:{...t,...v}})
      const excluded = descendants(graph,t.id)
      return <>
        <Text label="时间线名称" value={t.name} change={name => patch({name})}/>
        <div className="ev-field-pair">
          <Pick label="所属世界" value={t.worldId} options={worlds} disabled={existing}
            change={worldId => patch({worldId,parentTimelineId:null})}/>
          <Pick label="时间模型" value={t.timeModel} options={entries(models)} change={v => patch({timeModel:v as typeof t.timeModel})}/>
        </div>
        <Pick label="母时间线" value={t.parentTimelineId} options={inWorld(t.worldId).filter(p => !excluded.has(p.id))}
          empty="无母线" change={v => patch({parentTimelineId:v || null})}/>
        <Pick label="分支触发事件" value={t.branchEventId} options={events} empty="未指定" change={v => patch({branchEventId:v || null})}/>
        <Text label="说明" multiline value={t.description} change={description => patch({description})}/>
      </>
    }
    case 'putEventTime': {
      const t = draft.eventTime
      const patch = (v:Partial<EventTime>) => set({...draft,eventTime:{...t,...v}})
      const owner = graph.timelines.find(line => line.id === t.timelineId)?.worldId
      const calendars = (graph.calendars ?? []).filter(c => (!c.worldId || c.worldId === owner)&&(c.id===t.calendarId||(!c.status||c.status==='active')&&(c.schemaVersion===undefined||c.schemaVersion===1))).map(c => ({id:c.id,label:c.name+(c.status==='archived'?'（归档）':'')}))
      return <>
        <Pick label="发生事件" disabled={existing} value={t.eventId} options={events} change={eventId => patch({eventId})}/>
        <Pick label="所在时间线" disabled={existing} value={t.timelineId} options={tracks} change={timelineId => patch({timelineId,calendarId:null})}/>
        <div className="ev-field-pair">
          <Pick label="时间精度" value={t.precision} options={entries(precisions)}
            change={v => patch(v === 'unknown' ? {precision:'unknown',start:null,end:null} : {precision:v as typeof t.precision})}/>
          <Pick label="历法" value={t.calendarId ?? null} options={calendars} empty="本线默认" change={v => patch({calendarId:v || null})}/>
        </div>
        <Text label="本地时间描述" value={t.localTimeLabel} change={localTimeLabel => patch({localTimeLabel})}/>
        {t.precision !== 'unknown' && <div className="ev-field-pair">
          <Coordinate label="开始坐标" value={t.start} change={start => patch({start})}/>
          <Coordinate label="结束坐标" value={t.end} change={end => patch({end})}/>
        </div>}
        <p className="ev-hint">坐标使用当前历法的本地整数。相对或未知时间可以只写描述。</p>
      </>
    }
    case 'putTimeRelation': {
      const r = draft.relation
      const patch = (v:Partial<typeof r>) => set({...draft,relation:{...r,...v}})
      const eligible = (timelineId: string | null) => {
        const ids = new Set(graph.eventTimes.filter(t => t.timelineId === timelineId).map(t => t.eventId))
        return timelineId ? events.filter(e => ids.has(e.id)) : events
      }
      const available = eligible(r.timelineId)
      return <>
        <Pick label="关系范围" value={r.timelineId} options={tracks} empty="全项目" change={v => {
          const timelineId = v || null
          const options = eligible(timelineId)
          const sourceEventId = options.some(e => e.id === r.sourceEventId) ? r.sourceEventId : options[0]?.id ?? ''
          const targetEventId = options.some(e => e.id === r.targetEventId) ? r.targetEventId : options.find(e => e.id !== sourceEventId)?.id ?? sourceEventId
          patch({timelineId,sourceEventId,targetEventId})
        }}/>
        {available.length === 0 && <p className="ev-hint">请先在这条时间线上定位事件，或选用全项目范围。</p>}
        <div className="ev-field-pair">
          <Pick label="来源事件" value={r.sourceEventId} options={available} change={sourceEventId => patch({sourceEventId})}/>
          <Pick label="目标事件" value={r.targetEventId} options={available} change={targetEventId => patch({targetEventId})}/>
        </div>
        <Pick label="时序关系" value={r.relationType} options={entries(relationTypes)} change={v => patch({relationType:v as typeof r.relationType})}/>
        <Text label="说明" multiline value={r.description} change={description => patch({description})}/>
      </>
    }
    case 'putTransfer': {
      const t = draft.transfer
      const patch = (v:Partial<typeof t>) => set({...draft,transfer:{...t,...v}})
      return <>
        <Pick label="触发事件" value={t.triggerEventId} options={events}
          change={triggerEventId => patch({triggerEventId,sourceEventTimeId:null,targetEventTimeId:null})}/>
        <div className="tl-endpoints">{(['source','target'] as const).map(side => {
          const name = side === 'source' ? '来源' : '目标'
          const w = side === 'source' ? 'sourceWorldId' : 'targetWorldId'
          const line = side === 'source' ? 'sourceTimelineId' : 'targetTimelineId'
          const time = side === 'source' ? 'sourceEventTimeId' : 'targetEventTimeId'
          return <div className="tl-endpoint" key={side}>
            <Pick label={name + '世界'} value={t[w]} options={worlds} change={worldId => patch({
              [w]:worldId,[line]:inWorld(worldId)[0]?.id ?? '',[time]:null})}/>
            <Pick label={name + '时间线'} value={t[line]} options={inWorld(t[w])} change={id => patch({[line]:id,[time]:null})}/>
            <Pick label={name + '时间点'} value={t[time]} options={eventTimes(t[line],t.triggerEventId)} empty="未指定"
              change={id => patch({[time]:id || null})}/>
          </div>
        })}</div>
        <Text label="转移类型" value={t.transferType} change={transferType => patch({transferType})}/>
        <Text label="路径说明" multiline value={t.description} change={description => patch({description})}/>
      </>
    }
    case 'putLoop': {
      const l = draft.loop
      const patch = (v:Partial<typeof l>) => set({...draft,loop:{...l,...v}})
      const next = events.find(e => !l.events.some(member => member.eventId === e.id)) ?? events[0]
      return <>
        <div className="ev-field-pair"><label>作者判定的一致性<input list="tl-consistency" value={l.consistencyStatus??'unresolved'} onChange={e=>patch({consistencyStatus:e.target.value})}/></label>
          <datalist id="tl-consistency"><option value="unresolved">待确定</option><option value="consistent">自洽</option><option value="inconsistent">有矛盾</option></datalist>
          <label>作者判定的起源<input list="tl-origin" value={l.originStatus??'unresolved'} onChange={e=>patch({originStatus:e.target.value})}/></label>
          <datalist id="tl-origin"><option value="unresolved">待确定</option><option value="known">已知</option><option value="unknown">未知</option></datalist></div>
        <Text label="闭环名称" value={l.name} change={name => patch({name})}/>
        <Pick label="闭环类型" value={l.loopType} options={entries(loopTypes)} change={v => patch({loopType:v as typeof l.loopType})}/>
        <Text label="闭环说明" multiline value={l.description} change={description => patch({description})}/>
        <div className="ev-heading"><h3>参与顺序</h3><button type="button" disabled={!next || l.events.length >= 128}
          onClick={() => { if (next) patch({events:[...l.events,{eventId:next.id,role:'参与'}]}) }}><Icon name="plus" size={14}/>添加成员</button></div>
        {l.events.map((m,i) => <div className="tl-member" key={i}>
          <Pick label={'成员 ' + (i+1)} value={m.eventId} options={events}
            change={eventId => patch({events:l.events.map((v,n) => n === i ? {...v,eventId} : v)})}/>
          <Text label={'角色 ' + (i+1)} value={m.role} change={role => patch({events:l.events.map((v,n) => n === i ? {...v,role} : v)})}/>
          <div className="tl-member-tools">
            <button type="button" aria-label={'上移成员 ' + (i+1)} disabled={!i} onClick={() => {
              const order = [...l.events]; [order[i-1],order[i]] = [order[i],order[i-1]]; patch({events:order})
            }}><Icon name="up" size={14}/></button>
            <button type="button" aria-label={'移除成员 ' + (i+1)} onClick={() => patch({events:l.events.filter((_,n) => n !== i)})}>
              <Icon name="minus" size={14}/></button></div>
        </div>)}
        <p className="ev-hint">这里记录闭环的参与顺序。各事件的发生位置仍由事件时间决定。</p>
      </>
    }
  }
}
