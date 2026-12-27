import { useEffect, useRef,useState } from 'react'
import { Icon } from '../Icons'
import { eventTitle, timelineName, worldName } from './model'
import { TemporalProofView } from './TemporalProofView'
import { WorldNetwork } from './WorldNetwork'
import { TimelineEditor } from './TimelineEditor'
import { Loops, TimelineFacts, TimeRelations, TransferRoutes, type TimeView } from './TimelineViews'
import { models, readTimelineGraph, type TimelineAction, type TimelineEdit, type TimelineGraph, type TimelineWorkspaceProps } from './types'
import '../events/events.css'
import './timelines.css'

const views: Record<TimeView,string> = {facts:'事件时间',network:'世界网络',relations:'时间关系',transfers:'转移路径',loops:'叙事闭环',proof:'时序核对'}
const actionNames: Record<TimeView,string> = {facts:'定位事件',network:'添加时间线',relations:'添加时间关系',transfers:'添加转移路径',loops:'添加闭环',proof:''}
const hints: Record<TimeView,string> = {
  proof:'按实际时位、各作揭示顺序与因果来源核对同一事件。',
  network:'每列是一个世界。选择时间线可定位，选择连线可编辑分支或转移。',
  facts:'记录故事中实际发生的时间。章节中的呈现顺序可独立安排；各历法分别显示。',
  relations:'显示当前时间线和全项目的时间关系。可直接记录早晚、并行、穿越与循环。',
  transfers:'箭头从来源时间线指向目标时间线。选择端点可定位时间线，触发事件单独记录。',
  loops:'项目内显式记录的闭环。参与顺序描述闭环中的角色，与事件的发生时间分别记录。',
}

export function TimelineWorkspace(props:TimelineWorkspaceProps) {
  return <Workspace key={JSON.stringify([props.projectId,props.documentId])} {...props}/>
}
function Workspace({projectId,documentId,onDirtyChange,onClose,onOpenEvent,onOpenNode,initialTimelineId,initialData}:TimelineWorkspaceProps) {
  const [graph,setGraph] = useState<TimelineGraph|null>(initialData??null)
  const [attempt,setAttempt] = useState(0)
  const [loading,setLoading] = useState(!initialData)
  const [failed,setFailed] = useState(false)
  const [worldId,setWorld] = useState(initialData?.timelines.find(t=>t.id===initialTimelineId)?.worldId??'')
  const [lineId,setLine] = useState(initialTimelineId??'')
  const [view,setView] = useState<TimeView>('facts')
  const [draft,setDraft] = useState<TimelineEdit|null>(null)
  const [status,setStatus] = useState('')
  const seeded=useRef(!!initialData)
  useEffect(() => {
    if(seeded.current){seeded.current=false;return}
    let active = true
    setLoading(true);setFailed(false)
    readTimelineGraph(projectId).then(value => { if (active) {setGraph(value);if(initialTimelineId){const selected=value.timelines.find(t=>t.id===initialTimelineId);if(selected){setWorld(selected.worldId);setLine(selected.id)}}} })
      .catch(() => { if (active) setFailed(true) }).finally(() => { if (active) setLoading(false) })
    return () => { active = false }
  },[projectId,attempt])
  const world = graph?.worlds.find(w => w.id === worldId) ?? graph?.worlds[0]
  const lines = graph?.timelines.filter(t => t.worldId === world?.id) ?? []
  const line = lines.find(t => t.id === lineId) ?? (initialTimelineId&&lineId===initialTimelineId?undefined:lines[0])
  const ready = !!graph && !failed && !loading
  function locate(id:string,snapshot=graph) {
    const target = snapshot?.timelines.find(t => t.id === id)
    if (target) { setWorld(target.worldId);setLine(id);setStatus('') }
  }
  function edit(action:TimelineEdit,snapshot?:TimelineGraph) {
    if (ready) { if (snapshot) setGraph(snapshot); setDraft(action); setStatus('') }
  }
  function createLine() {
    if (!world) return
    edit({kind:'putTimeline',timeline:{id:crypto.randomUUID(),worldId:world.id,name:'',description:'',
      parentTimelineId:null,branchEventId:null,timeModel:'linear'}})
  }
  function canCreate() {
    if (!ready || !graph) return false
    switch (view) {
      case 'facts': case 'transfers': return !!line && !!graph.events.length
      case 'relations': return !!graph.events.length
      case 'network': return !!world
      case 'loops': return true
      case 'proof': return false
    }
  }
  function create() {
    if (!graph || !canCreate()) return
    const id = crypto.randomUUID()
    const eventId = graph.events[0]?.id
    switch (view) {
      case 'network': createLine(); break
      case 'facts':
        if (line) edit({kind:'putEventTime',eventTime:{id,eventId,timelineId:line.id,
          localTimeLabel:'',precision:'exact',start:null,end:null,calendarId:null}})
        break
      case 'relations': {
        const qualified = line && graph.events.filter(e => graph.eventTimes.some(t => t.eventId === e.id && t.timelineId === line.id))
        const scope = qualified && qualified.length >= 2 ? qualified : graph.events
        edit({kind:'putTimeRelation',relation:{id,sourceEventId:scope[0].id,targetEventId:scope[1]?.id ?? scope[0].id,
          timelineId:scope === qualified ? line!.id : null,relationType:scope.length === 1 ? 'loops_to' : 'before',description:''}})
        break
      }
      case 'transfers': {
        if (!line) return
        const target = graph.timelines.find(t => t.worldId !== line.worldId) ?? graph.timelines.find(t => t.id !== line.id) ?? line
        edit({kind:'putTransfer',transfer:{id,sourceWorldId:line.worldId,sourceTimelineId:line.id,targetWorldId:target.worldId,
          targetTimelineId:target.id,triggerEventId:eventId,transferType:'穿越',sourceEventTimeId:null,targetEventTimeId:null,description:''}})
        break
      }
      case 'loops':
        edit({kind:'putLoop',loop:{id,name:'',loopType:'unresolved',description:'',events:[]}})
    }
  }
  function saved(snapshot:TimelineGraph,action:TimelineAction) {
    setGraph(snapshot);setDraft(null)
    if (action.kind === 'putTimeline') locate(action.timeline.id,snapshot)
    if (action.kind === 'putEventTime') locate(action.eventTime.timelineId,snapshot)
    if (action.kind === 'putTimeRelation' && action.relation.timelineId) locate(action.relation.timelineId,snapshot)
    if (action.kind === 'putTransfer') locate(action.transfer.sourceTimelineId,snapshot)
    setStatus(action.kind==='archiveCalendar'?'历法已归档':action.kind.startsWith('remove') ? '已移除' : '已保存到项目')
  }
  return <section className="ev-shell tl-shell" aria-label="多世界与时间线">
    <header className="ev-top"><span className="tl-symbol"><Icon name="clockLine" size={20}/></span>
      <h2>叙事时空</h2><span className="ev-top-meta">{graph && graph.worlds.length + ' 个世界 · ' + graph.timelines.length + ' 条时间线'}</span>
      <span className="ev-grow"/><span className="ev-status" role="status">{loading ? '正在读取…' : status}</span>
      <button type="button" className="ev-icon-btn" aria-label="刷新时间网络" disabled={loading || !!draft} onClick={() => setAttempt(a => a+1)}><Icon name="refresh"/></button>
      <button type="button" className="ev-icon-btn" aria-label="关闭叙事时空" onClick={onClose}><Icon name="close"/></button></header>
    {failed && <div className="ev-load-error" role="alert">无法读取时间网络。{graph && '当前显示上次读取的内容。'}
      <button type="button" onClick={() => setAttempt(a=>a+1)}>重试读取</button></div>}
    {graph && <div className="ev-body tl-body"><aside className="ev-library tl-library" aria-label="世界与时间线目录">
      <div className="ev-heading"><h3><Icon name="world"/>世界与时间线</h3>
        <button type="button" disabled={!ready || !world} className="ev-text-action" onClick={createLine}><Icon name="plus" size={14}/>新时间线</button></div>
      {world ? <><select aria-label="选择世界" value={world.id} onChange={e => { setWorld(e.target.value);setLine('') }}>
        {graph.worlds.map(w => <option value={w.id} key={w.id}>{w.name}</option>)}</select>
        <div className="tl-tree">{lines.map(t => <button type="button" key={t.id} aria-pressed={line?.id === t.id}
          onClick={() => locate(t.id)}><Icon name={t.parentTimelineId ? 'graph' : 'clockLine'} size={15}/>
          <span><b>{t.name}</b><small>{t.parentTimelineId ? '母线 · ' + timelineName(graph,t.parentTimelineId) : models[t.timeModel]}</small></span></button>)}</div>
        {lines.length > 0 && <select className="tl-mobile-line" aria-label="选择时间线" value={line?.id} onChange={e=>locate(e.target.value)}>
          {lines.map(t=><option key={t.id} value={t.id}>{t.name}</option>)}</select>}</> :
        <p className="ev-hint">先在世界观中创建世界，即可添加时间线。</p>}
    </aside><div className="ev-detail tl-detail">
      <div className="tl-title" data-entity-kind="timeline" data-entity-id={line?.id}><div><small>{world ? worldName(graph,world.id) : '项目'}</small><h2 data-search-field="title">{line?.name ?? '时间网络'}</h2></div>
        {line && <button type="button" className="ev-text-action" disabled={!ready} onClick={() => edit({kind:'putTimeline',timeline:line})}>
          <Icon name="pen" size={14}/>编辑时间线</button>}</div>
      {line && <div className="tl-metadata">
        <details className="tl-model-info" key={line.id} data-entity-kind="timeline" data-entity-id={line.id}>
          <summary title="查看时间模型标识"><span data-search-field="timeModelLabel">{models[line.timeModel]}</span></summary>
          模型标识 <code data-search-field="timeModel">{line.timeModel}</code>
        </details>
        {line.parentTimelineId && <button type="button" onClick={()=>locate(line.parentTimelineId!)}>母线 · {timelineName(graph,line.parentTimelineId)}</button>}
        {line.branchEventId && <span>分支事件 · {eventTitle(graph,line.branchEventId)}</span>}</div>}
      {line?.description && <p className="tl-desc" data-entity-kind="timeline" data-entity-id={line?.id} data-search-field="description">{line.description}</p>}
      <nav className="tl-tabs" aria-label="时空视图">{(Object.keys(views) as TimeView[]).map(v =>
        <button type="button" key={v} aria-pressed={v === view} onClick={() => setView(v)}>{views[v]}</button>)}</nav>
      <section className="tl-content" aria-label={views[view]}><div className="ev-heading">
        <h3>{views[view]}</h3>{view!=='proof'&&<button type="button" disabled={!canCreate()} className="ev-text-action" onClick={create}>
          <Icon name="plus" size={14}/>{actionNames[view]}</button>}</div><p className="tl-hint">{hints[view]}</p>
        {view === 'proof' && <TemporalProofView projectId={projectId} documentId={documentId} revision={graph.revision} refresh={attempt} lineId={line?.id??''} worldId={world?.id??''}
          onOpenEvent={onOpenEvent} onOpenNode={onOpenNode} onEdit={edit}/>}
        {view === 'network' && <WorldNetwork graph={graph} selected={line?.id} locate={locate} edit={edit}/>}
        {view === 'facts' && <TimelineFacts graph={graph} line={line} edit={edit}/>}
        {view === 'relations' && <TimeRelations graph={graph} line={line} edit={edit}/>}
        {view === 'transfers' && <TransferRoutes graph={graph} line={line} edit={edit} locate={locate}/>}
        {view === 'loops' && <Loops graph={graph} line={line} edit={edit}/>}
        {!graph.events.length && view !== 'loops' && view !== 'network' && <p className="ev-hint">在「故事事件」中创建项目事件后，即可在此引用。</p>}
      </section>
    </div></div>}
    {draft && graph && <TimelineEditor initial={draft} graph={graph} projectId={projectId} documentId={documentId}
      onDirtyChange={onDirtyChange} dismiss={()=>setDraft(null)} saved={saved} refresh={setGraph}/>}
  </section>
}
