import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { EventEditor } from './EventEditor'
import type { EditAction } from './EventFields'
import { EventNetwork } from './EventNetwork'
import { readEventGraph, usageRoles, type EventAction, type EventGraph, type EventRelation, type EventWorkspaceProps } from './types'
import { StoryUsagePanel } from '../presentations/StoryUsagePanel'
import './events.css'

export function EventWorkspace(props: EventWorkspaceProps) {
  return <Workspace key={JSON.stringify([props.projectId, props.documentId,props.initialEventId,props.initialUsageId,props.initialUsageKind])} {...props}/>
}

function Workspace({projectId, documentId, works, onDirtyChange, onClose, initialEventId,initialUsageId,initialUsageKind,onTrace,initialData}: EventWorkspaceProps) {
  const [graph, setGraph] = useState<EventGraph | null>(initialData??null)
  const [attempt, setAttempt] = useState(0)
  const [loading, setLoading] = useState(!initialData)
  const [loadError, setLoadError] = useState(false)
  const [selectedId, setSelectedId] = useState(initialEventId ?? '')
  const [workId, setWorkId] = useState('')
  const [query, setQuery] = useState('')
  const [editor, setEditor] = useState<EditAction | null>(null)
  const [notice, setNotice] = useState('')
  const [usageProtected, protectUsage] = useState(false)
  const [eventProtected, protectEvent] = useState(false)
  const dirtyCallback=useRef(onDirtyChange);dirtyCallback.current=onDirtyChange
  useLayoutEffect(()=>{dirtyCallback.current?.(usageProtected||eventProtected)},[usageProtected,eventProtected])
  useLayoutEffect(()=>()=>dirtyCallback.current?.(false),[])
  const seeded=useRef(!!initialData)
  useEffect(() => {
    if(seeded.current){seeded.current=false;return}
    let active = true
    setLoading(true)
    setLoadError(false)
    readEventGraph(projectId).then(snapshot => {
      if (active) {
        setGraph(snapshot)
        if (initialEventId && !snapshot.events.some(e=>e.id===initialEventId)) {
          setNotice('关联事件已不可用，请核对事件目录。')
        }
      }
    }).catch(() => { if (active) setLoadError(true) })
      .finally(() => { if (active) setLoading(false) })
    return () => { active = false }
  }, [attempt, projectId, initialEventId])

  const events = useMemo(() => new Map(graph?.events.map(e => [e.id, e])), [graph])
  const filtered = useMemo(() => {
    const used = new Set(graph?.workLinks.filter(l => l.workId === workId).map(l => l.eventId))
    const term = query.trim().toLocaleLowerCase()
    return (graph?.events ?? []).filter(e => (!workId || used.has(e.id)) && (!term ||
      [e.title,e.description,e.eventCategory,...e.narrativeFunctions].some(value => value.toLocaleLowerCase().includes(term))))
  }, [graph, workId, query])
  const selected = filtered.find(e => e.id === selectedId) ?? (initialEventId&&selectedId===initialEventId?undefined:filtered[0])
  const links = graph?.workLinks.filter(l => l.eventId === selected?.id) ?? []
  const unusedWork = works.find(w => !links.some(l => l.workId === w.id))
  const otherEvent = graph?.events.find(e => e.id !== selected?.id)
  const writable = !!graph && !loading && !loadError && !usageProtected
  const liveGraph = useRef(graph)
  liveGraph.current = graph
  const canOpenRecord = useRef(false)
  canOpenRecord.current = writable && !editor
  async function openTraceRecord(displayed: EventRelation, current: () => boolean) {
    if (!canOpenRecord.current || !current()) return ''
    const snapshot = await readEventGraph(projectId)
    if (!canOpenRecord.current || !current()) return ''
    if (liveGraph.current !== graph) return '事件网络已变化，请核对当前路径。'
    const record = snapshot.relations.find(r => r.id === displayed.id)
    setGraph(snapshot)
    if (!record || record.sourceEventId !== displayed.sourceEventId || record.targetEventId !== displayed.targetEventId ||
        record.relationType !== displayed.relationType || record.isCanonical !== displayed.isCanonical ||
        record.description !== displayed.description || snapshot.revision !== graph?.revision) {
      return '事件网络已变化，已重新读取。请核对当前路径。'
    }
    edit({kind: 'putRelation', relation: record})
    return ''
  }
  function select(id: string) {
    if(usageProtected)return
    if (!filtered.some(e => e.id === id)) { setWorkId(''); setQuery('') }
    setSelectedId(id)
    setNotice('')
  }
  function edit(action: EditAction) {
    if (writable) { setNotice(''); setEditor(action) }
  }
  function newEvent() {
    edit({kind: 'putEvent', event: {id: crypto.randomUUID(), title: '', description: '', eventCategory: '行动',
      importance: 3, narrativeFunctions: []}})
  }
  function saved(snapshot: EventGraph, action: EventAction) {
    setGraph(snapshot)
    setEditor(null)
    if (action.kind === 'putEvent') {
      setSelectedId(action.event.id)
      if (!graph?.events.some(e => e.id === action.event.id)) { setWorkId(''); setQuery('') }
      else if (query) setQuery('')
    }
    setNotice(action.kind === 'removeRelation' ? '已移除关系' :
      action.kind === 'removeWorkLink' ? '已解除作品使用' : '已保存到项目')
  }

  return <section className="ev-shell" aria-label="故事事件与因果网络">
    <header className="ev-top"><span className="ev-app-icon"><Icon name="graph" size={20}/></span>
      <h2>故事事件</h2>
      <span className="ev-top-meta">{graph && `${graph.events.length} 个事件 · ${graph.relations.length} 条关系`}</span>
      <span className="ev-grow"/>
      <span className="ev-status" role="status">{loading ? '正在读取…' : notice}</span>
      <button type="button" className="ev-icon-btn" aria-label="刷新事件网络" disabled={loading || !!editor || usageProtected}
        onClick={() => { setNotice(''); setAttempt(a => a + 1) }}><Icon name="refresh"/></button>
      <button type="button" className="ev-icon-btn" aria-label="关闭故事事件" disabled={usageProtected} onClick={onClose}><Icon name="close"/></button>
    </header>
    {loadError && <div className="ev-load-error" role="alert"><Icon name="warning"/>无法读取事件网络。
      {graph && '当前显示上次读取的内容。'}
      <button type="button" onClick={() => setAttempt(a => a + 1)}>重试读取</button></div>}
    {graph && <div className="ev-body"><aside className="ev-library" aria-label="事件目录">
      <div className="ev-heading"><h3><Icon name="outline"/>事件目录</h3>
        <button type="button" className="ev-text-action" disabled={!writable} onClick={newEvent}>
          <Icon name="plus" size={14}/>新建事件</button></div>
      <label className="ev-search"><Icon name="search" size={15}/>
        <input aria-label="搜索事件" disabled={usageProtected} value={query} placeholder="搜索事件、类别或功能" onChange={e => setQuery(e.target.value)}/></label>
      <select aria-label="按使用作品筛选" disabled={usageProtected} value={workId} onChange={e => setWorkId(e.target.value)}>
        <option value="">项目内全部作品</option>{works.map(w => <option key={w.id} value={w.id}>{w.title}</option>)}</select>
      <div className="ev-list" aria-label="事件列表">{filtered.map(e =>
        <button type="button" key={e.id} disabled={usageProtected} aria-pressed={selected?.id === e.id} onClick={() => select(e.id)}>
          <span>{e.title}</span><small>{e.eventCategory}</small></button>)}</div>
      {graph.events.length > 0 && filtered.length === 0 && <p className="ev-hint">没有符合筛选条件的事件。</p>}
      {filtered.length > 0 && <label className="ev-mobile-picker">当前事件<select aria-label="当前事件" disabled={usageProtected} value={selected?.id}
        onChange={e => select(e.target.value)}>{filtered.map(e => <option key={e.id} value={e.id}>{e.title}</option>)}</select></label>}
    </aside>
    {selected ? <div className="ev-detail">
      <div className="ev-fact" data-entity-kind="storyEvent" data-entity-id={selected.id}><div className="ev-fact-top"><span className="ev-category" data-search-field="category">{selected.eventCategory}</span>
        {onTrace && <button type="button" className="ev-text-action" disabled={!writable || eventProtected}
          onClick={()=>onTrace(selected.id)}>追溯此事件</button>}
        <span className="ev-importance">重要性 {selected.importance}/5</span>
        <button type="button" className="ev-text-action" disabled={!writable}
          onClick={() => edit({kind: 'putEvent', event: selected})}><Icon name="pen" size={14}/>编辑事实</button></div>
        <h2 data-search-field="title">{selected.title}</h2>
        {selected.description && <p className="ev-description" data-search-field="description">{selected.description}</p>}
        {selected.narrativeFunctions.length > 0 && <div className="ev-functions-read"><small>叙事功能</small>
          {selected.narrativeFunctions.map((f, index) =>
            <span key={f} data-search-field={`functions/${index}`}>{f}</span>)}</div>}
      </div>
      <div inert={!writable}><EventNetwork event={selected} events={events} relations={graph.relations} onSelect={select}
        onOpenTraceRecord={openTraceRecord} onEdit={relation => edit({kind: 'putRelation', relation})}
        onEditEvent={() => edit({kind: 'putEvent', event: selected})}
        onAdd={() => { if (otherEvent) edit({kind: 'putRelation', relation: {id: crypto.randomUUID(),
          sourceEventId: selected.id, targetEventId: otherEvent.id, relationType: 'causes', description: '', isCanonical: true}}) }}/>
      </div>
      <section className="ev-work-usage"><div className="ev-heading"><h3><Icon name="book"/>作品使用 <small>{links.length}</small></h3>
        <button type="button" className="ev-text-action" disabled={!writable || !unusedWork}
          onClick={() => { if (unusedWork) edit({kind: 'putWorkLink', link: {eventId: selected.id, workId: unusedWork.id,
            usageRole: 'primary', adaptationNote: ''}}) }}><Icon name="plus" size={14}/>关联作品</button></div>
        {links.length ? <ul>{links.map(link => <li key={link.workId}><div><strong>{works.find(w => w.id === link.workId)?.title ?? '无法读取作品名称'}</strong>
          <small>{usageRoles[link.usageRole]}</small>{link.adaptationNote && <p>{link.adaptationNote}</p>}</div>
          <button type="button" onClick={() => edit({kind: 'putWorkLink', link})} disabled={!writable}
            aria-label={'编辑作品使用 · ' + (works.find(w => w.id === link.workId)?.title ?? link.workId)}><Icon name="pen" size={14}/></button>
        </li>)}</ul> : <p className="ev-hint">尚无作品使用此事件。</p>}
      </section>
      <StoryUsagePanel projectId={projectId} documentId={documentId} eventId={selected.id} initialRecordId={initialUsageId} initialRecordKind={initialUsageKind} refreshKey={graph.revision} disabled={!!editor||loading||loadError} onProtectedChange={protectUsage}/>
    </div> : <div className="ev-empty"><Icon name={graph.events.length ? 'search' : 'graph'} size={34}/>
      <h3>{graph.events.length ? '未找到事件' : '创建第一个故事事件'}</h3>
      <p>{graph.events.length ? '调整搜索内容或作品筛选。' : '记录项目里的事实，再连接它的原因与后果。'}</p>
      {graph.events.length ? <button type="button" onClick={() => { setQuery(''); setWorkId('') }}>清除筛选</button> :
        <button type="button" disabled={!writable} className="ev-primary" onClick={newEvent}>创建事件</button>}</div>}
    </div>}
    {editor && graph && <EventEditor initial={editor} graph={graph} works={works} projectId={projectId} documentId={documentId}
      onDirtyChange={protectEvent} onDismiss={() => setEditor(null)} onRefresh={setGraph} onSaved={saved}/>}
  </section>
}
