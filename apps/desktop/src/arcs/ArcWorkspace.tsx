import { useEffect, useState } from 'react'
import { Icon } from '../Icons'
import { ArcEditor } from './ArcEditor'
import { ArcHistory, ArcProfile, StateFacts } from './ArcViews'
import { editArc } from './model'
import { readArcGraph, type ArcAction, type ArcEdit, type ArcGraph, type ArcWorkspaceProps } from './types'
import '../events/events.css'
import './arcs.css'

export function ArcWorkspace(props:ArcWorkspaceProps){
  return <Workspace key={JSON.stringify([props.projectId,props.workId,props.documentId])} {...props}/>
}
function Workspace({projectId,documentId,workId,workTitle,onClose,onDirtyChange,initialCharacterId,initialArcId,initialChangeId,initialStateId}:ArcWorkspaceProps){
  const [graph,setGraph]=useState<ArcGraph|null>(null)
  const [attempt,setAttempt]=useState(0)
  const [loading,setLoading]=useState(true)
  const [failed,setFailed]=useState(false)
  const [characterId,setCharacter]=useState(initialCharacterId??'')
  const [query,setQuery]=useState('')
  const [stateId,setState]=useState(initialStateId??'')
  const [view,setView]=useState<'facts'|'arc'|'history'>('facts')
  const [draft,setDraft]=useState<ArcEdit|null>(null)
  const [notice,setNotice]=useState('')
  useEffect(()=>{
    let active=true
    setLoading(true);setFailed(false)
    readArcGraph(projectId,workId).then(s=>{if(active){
      const arc=initialArcId?s.arcs.find(a=>a.id===initialArcId):undefined;const change=initialChangeId?s.changes.find(c=>c.id===initialChangeId):undefined
      const state=initialStateId?s.states.find(v=>v.id===initialStateId):undefined
      if(initialArcId&&!arc||initialChangeId&&!change||initialStateId&&!state)throw new Error('关联人物记录已不可用。')
      const person=initialCharacterId??arc?.characterId??change?.characterId??state?.characterId
      if(person&&!s.characters.some(c=>c.id===person)||person&&[arc,change,state].some(v=>v&&v.characterId!==person))throw new Error('关联人物身份已变化。')
      setCharacter(person??'');setState(initialStateId??change?.stateId??'');setView(initialArcId?'arc':'facts');setGraph(s)
    }})
      .catch(()=>{if(active){setFailed(true);setNotice('关联记录已不可用，请重新核对人物与作品。')}}).finally(()=>{if(active)setLoading(false)})
    return ()=>{active=false}
  },[projectId,workId,attempt,initialCharacterId,initialArcId,initialChangeId,initialStateId])
  useEffect(()=>{if(!graph||!initialChangeId)return;const row=document.querySelector<HTMLElement>('[data-state-change-id="'+CSS.escape(initialChangeId)+'"]');row?.scrollIntoView({block:'center'});row?.focus({preventScroll:true})},[graph,initialChangeId])
  const term=query.trim().toLocaleLowerCase()
  const characters=graph?.characters.filter(c=>!term || c.name.toLocaleLowerCase().includes(term)) ?? []
  const names=new Set<string>(), repeated=new Set<string>()
  for(const c of graph?.characters??[]){if(names.has(c.name))repeated.add(c.name);names.add(c.name)}
  const personLabel=(c:{id:string;name:string})=>repeated.has(c.name)?c.name+' · '+c.id:c.name
  const character=characters.find(c=>c.id===characterId) ?? characters[0]
  const states=graph?.states.filter(s=>s.characterId===character?.id) ?? []
  const state=states.find(s=>s.id===stateId) ?? states[0]
  const changes=graph?.changes.filter(c=>c.characterId===character?.id && c.stateId===state?.id) ?? []
  const arc=graph?.arcs.find(a=>a.characterId===character?.id)
  const history=graph?.arcHistory.filter(v=>v.arc.characterId===character?.id) ?? []
  const ready=!!graph && !loading && !failed
  function choose(id:string){setCharacter(id);setState('');setNotice('')}
  function edit(a:ArcEdit){if(ready){setDraft(a);setNotice('')}}
  function newState(){
    if(character)edit({kind:'putState',state:{id:crypto.randomUUID(),characterId:character.id,stateCategory:'心理',stateName:'',
      description:'',valueType:'string'}})
  }
  function record(){
    if(!graph || !state || !character || !graph.events.length)return
    edit({kind:'appendChange',change:{id:crypto.randomUUID(),characterId:character.id,stateId:state.id,eventId:graph.events[0].id,
      beforeValue:null,afterValue:null,changeDescription:'',importance:3,effectiveEventTimeId:null,transferId:null}})
  }
  function editProfile(){
    if(!character)return
    edit(arc?editArc(arc):{kind:'putArc',arc:{id:crypto.randomUUID(),characterId:character.id,initialState:'',coreBelief:'',
      centralConflict:'',transformationDirection:'',finalState:'',arcType:''}})
  }
  function saved(snapshot:ArcGraph,action:ArcAction){
    setGraph(snapshot);setDraft(null)
    if(action.kind==='putState')setState(action.state.id)
    setNotice(action.kind==='appendChange'?'已追加变化事实':action.kind.startsWith('remove')?'已移除':'已保存到项目')
  }
  return <section className="ev-shell arc-shell" aria-label="人物状态与弧光">
    <header className="ev-top"><span className="arc-icon"><Icon name="people" size={20}/></span><h2>人物状态与弧光</h2>
      <span className="ev-top-meta">{workTitle}</span><span className="ev-grow"/><span className="ev-status" role="status">{loading?'正在读取…':notice}</span>
      <button type="button" className="ev-icon-btn" aria-label="刷新人物记录" disabled={loading || !!draft} onClick={()=>setAttempt(n=>n+1)}><Icon name="refresh"/></button>
      <button type="button" className="ev-icon-btn" aria-label="关闭人物状态与弧光" onClick={onClose}><Icon name="close"/></button></header>
    {failed && <div className="ev-load-error" role="alert">无法读取人物状态与弧光。{graph && '当前显示上次读取的内容。'}
      <button type="button" onClick={()=>setAttempt(n=>n+1)}>重试读取</button></div>}
    {graph && <div className="ev-body"><aside className="ev-library arc-library" aria-label="项目人物">
      <div className="ev-heading"><h3><Icon name="people"/>项目人物</h3><small>{graph.characters.length}</small></div>
      <label className="ev-search"><Icon name="search" size={15}/><input aria-label="搜索人物" placeholder="搜索人物" value={query} onChange={e=>setQuery(e.target.value)}/></label>
      <div className="ev-list">{characters.map(c=><button type="button" key={c.id} aria-pressed={c.id===character?.id}
        onClick={()=>choose(c.id)} aria-label={personLabel(c)}><span>{c.name}</span>{repeated.has(c.name)&&<small>{c.id}</small>}</button>)}</div>
      {!!characters.length && <select className="arc-mobile" aria-label="选择人物" value={character?.id} onChange={e=>choose(e.target.value)}>
        {characters.map(c=><option key={c.id} value={c.id}>{personLabel(c)}</option>)}</select>}
    </aside>
    {character?<div className="ev-detail arc-detail">
      <div className="arc-title"><small>{view==='facts'?'项目人物档案':'作品 · '+workTitle}</small><h2>{character.name}</h2></div>
      <nav className="arc-tabs" aria-label="人物记录视图">{([['facts','状态与变化'],['arc','作品弧光'],['history','弧光历史']] as const).map(([key,name])=>
        <button key={key} type="button" aria-pressed={view===key} onClick={()=>setView(key)}>{name}</button>)}</nav>
      {view==='facts'?<section className="arc-content"><div className="ev-heading"><h3>状态定义</h3>
        <button type="button" className="ev-text-action" disabled={!ready} onClick={newState}><Icon name="plus" size={14}/>新建状态</button></div>
        {state?<><div className="arc-state-choice"><select aria-label="选择状态" value={state.id} onChange={e=>setState(e.target.value)}>
          {states.map(s=><option value={s.id} key={s.id}>{s.stateCategory} / {s.stateName}</option>)}</select>
          <button type="button" className="ev-text-action" disabled={!ready} onClick={()=>edit({kind:'putState',state})}><Icon name="pen" size={14}/>编辑定义</button></div>
          <div className="ev-heading arc-changes-head"><h3>变化事实</h3><button type="button" className="ev-text-action" disabled={!ready || !graph.events.length}
            onClick={record}><Icon name="plus" size={14}/>记录变化</button></div>
          <StateFacts state={state} changes={changes} graph={graph} initialChangeId={initialChangeId}/>
          {!graph.events.length && <p className="ev-hint">在「故事事件」中创建事件后，即可追加变化事实。</p>}</>:
          <p className="arc-empty">先为人物定义一个状态，再记录哪些事件改变了它。</p>}
      </section>:view==='arc'?<section className="arc-content"><div className="ev-heading"><h3>{arc?arc.arcType:'作品弧光'}</h3>
        <button type="button" className="ev-text-action" disabled={!ready} onClick={editProfile}><Icon name={arc?'pen':'plus'} size={14}/>
          {arc?'编辑弧光':'建立弧光'}</button></div>
        {arc?<><small>v{arc.version} · {workTitle}</small><ArcProfile arc={arc}/></>:
          <p className="arc-empty">可为「{workTitle}」单独记录这个人物的信念、冲突和转变。</p>}</section>:
        <section className="arc-content"><div className="ev-heading"><h3>版本对照</h3><small>{history.length} 个版本</small></div>
          <ArcHistory key={character.id} projectId={projectId} entries={history}/></section>}
    </div>:<div className="ev-empty"><Icon name="people" size={30}/><h3>{query?'未找到人物':'项目还没有人物'}</h3>
      {query?<button type="button" onClick={()=>setQuery('')}>清除搜索</button>:<p>在人物档案中建立项目人物后，即可记录状态与弧光。</p>}</div>}
    </div>}
    {draft && graph && <ArcEditor initial={draft} graph={graph} projectId={projectId} workTitle={workTitle} workId={workId} documentId={documentId}
      onDirtyChange={onDirtyChange} dismiss={()=>setDraft(null)} refresh={setGraph} saved={saved}/>}
  </section>
}
