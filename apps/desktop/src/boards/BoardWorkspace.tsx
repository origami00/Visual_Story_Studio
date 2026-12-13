import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react'
import { Icon } from '../Icons'
import { BoardCanvas, CardFace } from './BoardCanvas'
import { BoardInspector } from './BoardInspector'
import { BoardHandoff,type HandoffRequest } from './BoardHandoff'
import { BoardReferences } from './BoardReferences'
import { copyBoard, newBoard, newCard, orderCards, readBoards, saveBoard,
  type Board, type BoardCard, type BoardGraph, type BoardWorkspaceProps, type SaveBoardRequest } from './model'
import '../events/events.css'
import './boards.css'

type Draft={board:Board|null; baseline:Board|null; undo:Board[]; redo:Board[]}
const opened=(board:Board|null):Draft=>({board,baseline:board,undo:[],redo:[]})
const same=(a:Board|null,b:Board|null)=>a===b || JSON.stringify(a)===JSON.stringify(b)
type Props = BoardWorkspaceProps & {initialSearch?:{data:BoardGraph;boardId:string;cardId:string}}
export function BoardWorkspace(props:Props) {
  return <Workspace key={JSON.stringify([props.projectId,props.workId,props.documentId])} {...props}/>
}
function Workspace({projectId,workId,documentId,onClose,onDirtyChange,onOpenShots,initialSearch}:Props) {
  const [origin]=useState(initialSearch)
  const [graph,setGraph]=useState<BoardGraph|null>(origin?.data??null)
  const [draft,setDraft]=useState<Draft>(()=>opened(origin?.data.boards.find(b=>b.id===origin.boardId)??null))
  const [selected,setSelected]=useState(origin?.cardId??'')
  const [status,setStatus]=useState('')
  const [error,setError]=useState('')
  const [reading,setReading]=useState(!origin)
  const [attempt,setAttempt]=useState(0)
  const [busy,setBusy]=useState(false)
  const [retry,setRetry]=useState<SaveBoardRequest|null>(null)
  const [conflict,setConflict]=useState(false)
  const [confirm,setConfirm]=useState(false)
  const [closing,setClosing]=useState(false)
  const [handoff,setHandoff]=useState<HandoffRequest|null>(null)
  const [referenceBoard,setReferenceBoard]=useState<string|null>(null)
  const [publishing,setPublishing]=useState(false)
  const [moving,setMoving]=useState(false)
  const [composing,setComposing]=useState(false)
  const [dragId,setDragId]=useState('')
  const lock=useRef(false)
  const mounted=useRef(false)
  const referenceButton=useRef<HTMLButtonElement>(null)
  const strip=useRef<HTMLOListElement>(null)
  const notify=useRef(onDirtyChange)
  notify.current=onDirtyChange
  const {board}=draft
  const dirty=!same(draft.board,draft.baseline)
  const guarded=dirty || composing || !!retry || busy || moving || publishing
  const locked=busy || !!retry || conflict || confirm || !!handoff || !!referenceBoard
  const current=board?.cards.find(c=>c.id===selected)??(origin&&selected===origin.cardId?undefined:board?.cards[0])
  const index=board && current?board.cards.indexOf(current):-1
  useLayoutEffect(()=>{mounted.current=true;return ()=>{mounted.current=false;notify.current?.(false)}},[])
  useLayoutEffect(()=>{notify.current?.(guarded)},[guarded])
  useEffect(()=>{if(closing && !guarded)onClose()},[closing,guarded,onClose])
  useEffect(()=>{
    if(origin&&attempt===0)return
    let live=true
    setReading(true);setError('')
    readBoards(projectId,workId).then(g=>{if(live){setGraph(g);setDraft(opened(g.boards[0]??null))}})
      .catch(()=>{if(live)setError('无法读取故事板，请重试。')}).finally(()=>{if(live)setReading(false)})
    return ()=>{live=false}
  },[projectId,workId,attempt,origin])
  function change(next:Board) {
    if(locked || lock.current)return
    setDraft(s=>!s.board || same(s.board,next)?s:{...s,board:next,undo:[...s.undo.slice(-79),s.board],redo:[]})
    setStatus('');setError('')
  }
  function travel(undo:boolean) {
    if(locked || lock.current)return
    setDraft(s=>{
      const source=undo?s.undo:s.redo
      if(!s.board || !source.length)return s
      return {...s,board:source[source.length-1],undo:undo?source.slice(0,-1):[...s.undo,s.board],
        redo:undo?[...s.redo,s.board]:source.slice(0,-1)}
    })
    setStatus('')
  }
  function choose(b:Board|null) {
    setDraft(opened(b));setSelected('');setStatus('');setError('');setConfirm(false)
  }
  function add(kind:BoardCard['display']['kind']) {
    if(!board)return
    const c=newCard(board,kind)
    change({...board,cards:[...board.cards,c]});setSelected(c.id)
  }
  async function commit() {
    if(lock.current || !graph || !board || conflict || confirm || moving || composing)return
    if(!retry && (!board.title.trim() || board.cards.some(c=>!c.display.title.trim()))) {
      setError('请填写板名和每张卡片的标题。');return
    }
    const req=retry??{projectId,workId,documentId,commandId:crypto.randomUUID(),expectedRevision:graph.revision,board}
    lock.current=true;setBusy(true);setError('');setStatus('')
    try{
      const updated=await saveBoard(req)
      if(!mounted.current)return
      const saved=updated.boards.find(b=>b.id===req.board.id)
      if(!saved)throw Error('MIGRATION_COMMIT_UNKNOWN')
      setGraph(updated);setDraft(opened(saved));setRetry(null);setStatus('已保存到项目')
    }catch(reason){
      if(!mounted.current)return
      const code=String(reason)
      if(code.includes('REVISION_CONFLICT')){
        setRetry(null);setConflict(true);setError('磁盘上的故事板已更新。可以保留本稿副本，或读取已保存的版本。')
      }else if(['COMMAND_INVALID','BOARD_SCOPE_INVALID','BOARD_DATA_INVALID','IDEMPOTENCY_KEY_REUSED','COMMAND_PERMISSION_DENIED','PROJECT_BUSY',
        'TARGET_NOT_FOUND','MIGRATION_SQL_FAILED','HISTORY_INVALID'].some(c=>code.includes(c))){
        setRetry(null);setError(code.includes('PROJECT_BUSY')?'项目忙，请稍后再保存。':'保存被拒绝。请核对归属、标题和图片版本后重试。')
      }else{
        setRetry(req);setError('保存结果未知。请重试原提交以核对结果。')
      }
    }finally{lock.current=false;if(mounted.current)setBusy(false)}
  }
  async function resolve(asCopy:boolean) {
    if(!board || lock.current)return
    lock.current=true;setBusy(true)
    try{
      const latest=await readBoards(projectId,workId)
      if(!mounted.current)return
      setGraph(latest);setConflict(false);setRetry(null);setError('')
      if(asCopy){setDraft({...opened(null),board:copyBoard(board)});setSelected('');setStatus('已保留本稿副本，可另行保存')}
      else choose(latest.boards.find(b=>b.id===board.id)??latest.boards[0]??null)
    }catch{if(mounted.current)setError('无法读取最新版本，本稿保留。可重新选择。')}
    finally{lock.current=false;if(mounted.current)setBusy(false)}
  }
  function close() {
    if(busy || composing || retry || moving || publishing)return
    if(handoff){setHandoff(null);return}
    if(referenceBoard){closeReferences();return}
    if(dirty){setConfirm(true);return}
    onClose()
  }
  function closeReferences() {
    setReferenceBoard(null)
    requestAnimationFrame(()=>referenceButton.current?.focus())
  }
  function locateReferenceCard(refreshed:BoardGraph,saved:Board,id:string) {
    setGraph(refreshed)
    choose(saved)
    setSelected(id)
    setReferenceBoard(null)
    requestAnimationFrame(()=>strip.current?.querySelector<HTMLButtonElement>(`[data-strip-card="${CSS.escape(id)}"]`)?.focus())
  }
  function keys(e:KeyboardEvent) {
    if(e.nativeEvent.isComposing || e.keyCode===229)return
    if(e.key==='Escape'){
      if(guarded || confirm){e.preventDefault();e.stopPropagation();if(confirm)setConfirm(false);else close()}
      return
    }
    if(!(e.ctrlKey||e.metaKey) || locked)return
    const k=e.key.toLowerCase()
    if(k==='s'){e.preventDefault();if(dirty)void commit();return}
    if((e.target as Element).closest('input,textarea,select,[contenteditable=true]'))return
    if(k==='z' || k==='y'){e.preventDefault();travel(k==='z'&&!e.shiftKey)}
  }
  return <section className="ev-shell bd-shell" aria-label="视觉故事板" onKeyDown={keys}
    onCompositionStartCapture={()=>setComposing(true)} onCompositionEndCapture={()=>setComposing(false)}>
    <header className="ev-top"><span className="ev-app-icon"><Icon name="film" size={20}/></span><h2>视觉故事板</h2>
      <span className="ev-grow"/><span role="status" className="ev-status">{busy?'正在处理…':status || (dirty?'有未保存的更改':'')}</span>
      <button type="button" className="ev-icon-btn" aria-label="关闭视觉故事板" disabled={busy || !!retry || moving} onClick={close}><Icon name="close"/></button></header>
    {error && <div className="bd-notice" role="alert">{error}
      {!graph && !reading && <button onClick={()=>setAttempt(n=>n+1)}>重试读取</button>}
      {retry && <button disabled={busy} onClick={()=>void commit()}>重试原提交</button>}
      {conflict && <><button disabled={busy} onClick={()=>void resolve(true)}>保留本稿副本</button><button disabled={busy} onClick={()=>void resolve(false)}>使用磁盘版本</button></>}</div>}
    {confirm && <div className="bd-notice" role="alert">放弃本次未保存的故事板更改？
      <button autoFocus onClick={()=>setConfirm(false)}>继续编辑</button><button onClick={()=>{choose(draft.baseline);setClosing(true)}}>放弃并关闭</button></div>}
    {reading?<p className="bd-loading">正在读取故事板…</p>:graph && <>
      <nav className="bd-tools" aria-label="故事板工具"><label className="bd-choose"><Icon name="layers"/><select aria-label="切换故事板" disabled={guarded || locked || !graph.boards.length}
        value={board?.id??''} onChange={e=>choose(graph.boards.find(b=>b.id===e.target.value)??null)}>
        {board && !graph.boards.some(b=>b.id===board.id) && <option value={board.id}>{board.title||'未命名故事板'}（草稿）</option>}
        {!board && <option value="">尚无故事板</option>}
        {graph.boards.map(b=><option value={b.id} key={b.id}>{b.title}{b.workId?'':' · 项目'}</option>)}</select></label>
        <button disabled={guarded || locked} onClick={()=>{setDraft({...opened(null),board:newBoard(workId)});setSelected('');setStatus('')}}><Icon name="plus"/>新建故事板</button>
        {board && <><i/><button disabled={locked} onClick={()=>add('shot')}><Icon name="film"/>添加分镜</button>
          <button disabled={locked} onClick={()=>add('note')}><Icon name="pen"/>添加笔记</button>
          {onOpenShots && <button disabled={guarded || locked || !draft.baseline} onClick={()=>onOpenShots(board.id,current?.id)}><Icon name="film"/>镜头管理</button>}
          <button type="button" ref={referenceButton} disabled={guarded || locked || !draft.baseline}
            onClick={()=>setReferenceBoard(board.id)}><Icon name="image"/>参考图库</button>
          <button type="button" disabled={guarded || locked || !draft.baseline || board.boardType!=='storyboard' || !board.cards.some(c=>c.display.kind==='shot')}
            onClick={()=>setHandoff({projectId,workId,documentId,boardId:board.id,boardRevision:graph.revision})}>图文分镜交付</button>
          <span className="ev-grow"/><button aria-label="撤销故事板编辑" disabled={locked || !draft.undo.length} onClick={()=>travel(true)}><Icon name="undo"/></button>
          <button aria-label="重做故事板编辑" disabled={locked || !draft.redo.length} onClick={()=>travel(false)}><Icon name="redo"/></button>
          <button className="ev-primary" disabled={!dirty || locked || moving} onClick={()=>void commit()}><Icon name="saved"/>保存故事板</button></>}
      </nav>
      {board?<div className="bd-body"><div className="bd-stage"><div className="bd-stage-heading"><h3>{board.title||'未命名故事板'}</h3>
        <span>{board.cards.length} 张卡片 · {board.connections.length} 条连线</span></div>
        <BoardCanvas projectId={projectId} board={board} active={current?.id??''} select={setSelected} locked={locked}
          change={change} moving={setMoving}/>
        <section className="bd-strip" aria-label="分镜序列"><div><strong><Icon name="film" size={14}/>分镜序列</strong>
          <button aria-label="前移卡片" disabled={locked || index<=0} onClick={()=>change(orderCards(board,index,index-1))}><Icon name="left" size={14}/></button>
          <button aria-label="后移卡片" disabled={locked || index<0 || index===board.cards.length-1} onClick={()=>change(orderCards(board,index,index+1))}><Icon name="right" size={14}/></button></div>
          {board.cards.length?<ol ref={strip}>{board.cards.map((c,i)=><li key={c.id} onDragOver={e=>{if(dragId)e.preventDefault()}} onDrop={e=>{
            e.preventDefault();if(!locked && dragId)change(orderCards(board,board.cards.findIndex(c=>c.id===dragId),i));setDragId('')
          }}><button data-strip-card={c.id} draggable={!locked} onDragStart={e=>{setDragId(c.id);e.dataTransfer.setData('text/plain',c.id);e.dataTransfer.effectAllowed='move'}}
            onDragEnd={()=>setDragId('')} aria-label={'序列卡片 · '+c.display.title} aria-pressed={current?.id===c.id}
            onClick={()=>setSelected(c.id)}><CardFace projectId={projectId} card={c} index={i}/></button></li>)}</ol>:<p>分镜按这里的顺序呈现。</p>}
        </section></div>
        <BoardInspector board={board} graph={graph} workId={workId} selected={current} stored={!!draft.baseline} change={change} locked={locked}
          remove={()=>{if(current){change({...board,cards:board.cards.filter(c=>c.id!==current.id),
            connections:board.connections.filter(e=>e.sourceId!==current.id && e.targetId!==current.id)});setSelected('')}}}/>
      </div>:<div className="bd-start"><Icon name="film" size={38}/><h3>尚无故事板</h3><p>新建故事板，安排分镜、作品节点与参考图片。</p></div>}
    </>}
    {handoff&&<BoardHandoff request={handoff} onClose={()=>{if(!publishing)setHandoff(null)}}
      onReload={()=>{setHandoff(null);void resolve(false)}} onPublishing={setPublishing}/>}
    {referenceBoard&&<BoardReferences projectId={projectId} workId={workId} boardId={referenceBoard}
      onClose={closeReferences} onLocate={locateReferenceCard}/>}
  </section>
}
