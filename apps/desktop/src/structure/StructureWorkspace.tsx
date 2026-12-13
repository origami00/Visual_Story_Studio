import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react'
import { explain, type Project, type Work } from '../native'
import { LinkForm, NodeForm, PlacementForm, TemplateForm } from './NodeForms'
import { StructureForm } from './StructureForm'
import { StructureHistory } from './StructureHistory'
import { structures, type Action, type BodyLink, type StoryNode, type StructureView } from './structureApi'
import { arrange, matchRows } from './tree'
import { SceneBoard } from '../scenes'
import { fromNativeStructure, toNativeSceneAction } from '../scenes/native'
import { StoryUsagePanel } from '../presentations/StoryUsagePanel'
import { storyUsage,type UsageCatalog } from '../presentations/types'
import type {StoryInitialLocation} from '../storyLocation'
import {NodeWritingLinks} from './NodeWritingLinks'
import {SavedSceneFields} from './SavedSceneFields'
import type {NodeWritingTarget} from './nodeWriting'
import './structure.css'

interface Props {
  project: Project
  work: Work
  currentId: string
  initialNodeId?: string
  initialData?:StructureView
  initialLocation?:StoryInitialLocation
  onOpenChapter: (documentId:string, chapterId:string) => void
  onOpenWriting?: (target:NodeWritingTarget,scene:boolean)=>Promise<void>
  onClose: () => void
}
type Panel = {kind:'template'|'history'} | {kind:'create';parentId:string|null;levelId:string} |
  {kind:'update'|'move'|'copy'|'archive'|'restore'|'link';node:StoryNode} | {kind:'unlink';linkId:string;title:string}

export function StructureWorkspace(props:Props) {
  return <Workspace key={JSON.stringify([props.project.id,props.work.documentId])} {...props}/>
}
function Workspace({ project, work, currentId, onClose, onOpenChapter, initialNodeId,initialLocation,initialData,onOpenWriting }: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const heading = useRef<HTMLHeadingElement>(null)
  const choices = useRef<HTMLDivElement>(null)
  const alive = useRef(false)
  const writing = useRef(false)
  const composing=useRef(false)
  const previousRequest = useRef<{signature:string; id:string} | undefined>(undefined)
  const drag = useRef<{id:string; pointer:number; x:number; y:number; frame:number} | null>(null)
  const titleId = useId()
  const [view, setView] = useState<StructureView|undefined>(initialData)
  const [load, setLoad] = useState(0)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [selection, setSelection] = useState<string|null>(initialNodeId??null)
  const [panel, setPanel] = useState<Panel>()
  const [text, setText] = useState('')
  const [levelId, setLevelId] = useState('')
  const [archived, setArchived] = useState(false)
  const [linkedOnly, setLinkedOnly] = useState(false)
  const [cards, setCards] = useState(false)
  const [sceneMode, setSceneMode] = useState(false)
  const [sceneLevel, setSceneLevel] = useState('')
  const [sceneStartNode,setSceneStartNode]=useState(initialNodeId)
  const [sceneDraftProtected, protectScene] = useState(false)
  const [usageProtected, protectUsage] = useState(false)
  const [usage,setUsage] = useState<UsageCatalog>()
  const sceneProtected=sceneDraftProtected||usageProtected
  const [folded, setFolded] = useState(() => new Set<string>())
  const [drop, setDrop] = useState<{id:string;after:boolean}|null>(null)
  const template = view?.templates.find(t => t.id === view.templateId)
  const levels = useMemo(() => new Map(template?.levels.map(l => [l.id,l])), [template])
  const {rows,byParent} = useMemo(() => arrange(view?.nodes ?? []), [view?.nodes])
  const byId = useMemo(() => new Map(view?.nodes.map(n => [n.id,n])), [view?.nodes])
  const linked = useMemo(() => linkedOnly ? new Set(view?.links.filter(l =>
    l.documentId === work.documentId && l.chapterId === currentId).map(l => l.nodeId)) : null,
    [linkedOnly,view?.links,work.documentId,currentId])
  const visible = useMemo(() => matchRows(rows,text,levelId,archived,linked,cards ? new Set() : folded),
    [rows,text,levelId,archived,linked,cards,folded])
  const selected = visible.find(row => row.node.id === selection)?.node ?? (initialNodeId&&selection===initialNodeId?undefined:visible[0]?.node)
  const level = selected && levels.get(selected.levelId)
  const nextLevel = level?.allowChildren ? template?.levels.find(l => l.index === level.index+1) : undefined
  const rootLevel = template?.levels.find(l => l.index === 1)
  const links = view?.links.filter(l => l.nodeId === selected?.id) ?? []
  function canOpen(link: Pick<BodyLink,'documentId'|'chapterId'|'chapterArchived'>) {
    return !link.chapterArchived && project.works.some(doc=>doc.id===work.id && doc.documentId===link.documentId &&
      doc.chapters.some(chapter=>chapter.id===link.chapterId && !chapter.archived))
  }
  function openLink(link: Pick<BodyLink,'documentId'|'chapterId'|'chapterArchived'>) {
    if (canOpen(link)) onOpenChapter(link.documentId,link.chapterId)
  }
  const sceneBoard = useMemo(() => view && sceneLevel && template?.levels.some(l => l.id === sceneLevel)
    ? fromNativeStructure(project.id,view,sceneLevel,work.title,usage,project.manuscriptDocuments) : undefined,
    [project.id,project.manuscriptDocuments,view,sceneLevel,template,work.title,usage])

  useLayoutEffect(() => {
    alive.current = true
    const el = dialog.current!
    el.showModal()
    heading.current?.focus()
    return () => { alive.current = false; if (drag.current) cancelAnimationFrame(drag.current.frame); el.close() }
  }, [])
  const seeded=useRef(!!initialData)
  useEffect(() => {
    if(seeded.current){seeded.current=false;let current=true;void storyUsage.read(project.id,work.documentId).then(data=>{if(current)setUsage(data)}).catch(()=>{if(current)setError('正式叙事关联未读取，请重新读取后编辑。')});return()=>{current=false}}
    let current = true
    setError('')
    setView(undefined)
    setUsage(undefined)
    void storyUsage.read(project.id,work.documentId).then(data=>{if(current)setUsage(data)}).catch(()=>{if(current)setError('正式叙事关联未读取，请重新读取后编辑场序。')})
    void structures.read(project.id,work.id,work.documentId).then(
      data => { if (current) {
        if (data.workId!==work.id || data.documentId!==work.documentId) {
          setError('未能核对故事骨架所用的小说文稿。');return
        }
        setView(data)
        setSelection(initialNodeId ?? data.selectedId)
        const target=initialNodeId?data.nodes.find(n=>n.id===initialNodeId):undefined
        if(target&&initialLocation){setArchived(target.archived);setText('');setLevelId('');setLinkedOnly(false);setFolded(new Set());if(!target.archived&&['clue','sceneCharacter','scene'].includes(initialLocation.kind)){setSceneMode(true);setSceneLevel(target.levelId)}}
        if (initialNodeId && !data.nodes.some(n=>n.id===initialNodeId && (!n.archived||initialLocation?.archived))) {
          setError('关联节点已不可用，请核对故事骨架。')
        }
      } },
      cause => { if (current) setError(explain(cause)) },
    )
    return () => { current = false }
  }, [project.id,work.id,work.documentId,load])

  useEffect(()=>{if(!view||!initialLocation||!initialLocation.archived)return;const key=initialLocation.clueId??initialLocation.id;const row=dialog.current?.querySelector<HTMLElement>('[data-clue-id="'+CSS.escape(key)+'"]');row?.scrollIntoView({block:'center'});row?.focus({preventScroll:true})},[view,initialLocation])
  function usageCommitted(data:UsageCatalog){
    setUsage(data);writing.current=true;setBusy(true)
    void structures.read(project.id,work.id,work.documentId).then(next=>{if(alive.current)setView(next)})
      .catch(()=>{if(alive.current)setError('叙事关联已保存，但骨架尚未重新读取。请重新读取后继续。')})
      .finally(()=>{writing.current=false;if(alive.current)setBusy(false)})
  }
  async function commit(action:Action) {
    if (writing.current || !view) throw new Error('正在处理另一项操作，请稍候。')
    writing.current = true
    setBusy(true)
    setError('')
    const signature = JSON.stringify([view.revision,action])
    if (previousRequest.current?.signature !== signature) previousRequest.current = {signature,id:crypto.randomUUID()}
    try {
      const data = await structures.edit(project.id,work.id,work.documentId,view.revision,previousRequest.current.id,action)
      if (data.workId!==work.id || data.documentId!==work.documentId) throw new Error('未能核对故事骨架所用的小说文稿。')
      if (!alive.current) return
      previousRequest.current = undefined
      setView(data)
      try { const live=await storyUsage.read(project.id,work.documentId);if(alive.current)setUsage(live) }
      catch {if(alive.current)setError('骨架已保存，但正式叙事关联尚未重新读取。请重新读取后继续。')}
      const nextId = data.selectedId ?? selected?.id ?? null
      setSelection(nextId)
      if (action.kind === 'create' || action.kind === 'copy' || action.kind === 'move' || action.kind === 'restore') {
        setText(''); setLevelId(''); setLinkedOnly(false); setArchived(false); setFolded(new Set())
      }
      if (action.kind === 'archive') setArchived(true)
    } catch (cause) {
      const raw = cause instanceof Error ? cause.message : String(cause)
      const message = raw === 'REVISION_CONFLICT' ? '作品版本已经变化。请先保留输入，关闭此表单后重新读取骨架。' : explain(cause)
      if (alive.current) setError(message)
      throw new Error(message)
    }
    finally { writing.current = false; if (alive.current) setBusy(false) }
  }

  function toggle(id:string) {
    setFolded(old => {
      const next = new Set(old)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  }
  function rowKeys(e:KeyboardEvent<HTMLButtonElement>, node:StoryNode, i:number) {
    if (e.nativeEvent.isComposing || e.altKey || e.metaKey || e.ctrlKey) return
    let next = i
    if (e.key === 'ArrowDown') next = Math.min(i+1,visible.length-1)
    else if (e.key === 'ArrowUp') next = Math.max(0,i-1)
    else if (e.key === 'Home') next = 0
    else if (e.key === 'End') next = visible.length-1
    else if (!cards && e.key === 'ArrowLeft') {
      if (!folded.has(node.id) && byParent.has(node.id)) toggle(node.id)
      else { const parent = visible.findIndex(r => r.node.id === node.parentId); if (parent >= 0) next = parent }
    } else if (!cards && e.key === 'ArrowRight') {
      if (folded.has(node.id)) toggle(node.id)
      else if (visible[i+1]?.node.parentId === node.id) next = i+1
    } else return
    e.preventDefault()
    setSelection(visible[next].node.id)
    choices.current?.querySelectorAll<HTMLButtonElement>('.node-choice')[next]?.focus()
  }
  function dropTarget() {
    const d = drag.current
    if (!d || !view) return null
    const row = document.elementFromPoint(d.x,d.y)?.closest<HTMLElement>('[data-structure-id]')
    if (!row || !choices.current?.contains(row)) return null
    const node = byId.get(row.dataset.structureId ?? '')
    const from = byId.get(d.id)
    if (!node || !from || node.id === from.id || node.archived || node.levelId !== from.levelId) return null
    const rect = row.getBoundingClientRect()
    return {node,after:d.y >= rect.top + rect.height/2}
  }
  function stopDrag() {
    if (drag.current) cancelAnimationFrame(drag.current.frame)
    drag.current = null
    setDrop(null)
  }
  function beginDrag(e:PointerEvent<HTMLButtonElement>, node:StoryNode) {
    if (e.button !== 0 || busy || drag.current) return
    e.currentTarget.setPointerCapture(e.pointerId)
    drag.current = {id:node.id,pointer:e.pointerId,x:e.clientX,y:e.clientY,frame:0}
    const tick = () => {
      const d = drag.current
      const list = choices.current
      if (!d || !list) return
      const rect = list.getBoundingClientRect()
      if (d.y < rect.top + 22) list.scrollTop -= 7
      if (d.y > rect.bottom - 22) list.scrollTop += 7
      const dest = dropTarget()
      setDrop(old => (old?.id === dest?.node.id && old?.after === dest?.after)
        ? old : dest ? {id:dest.node.id,after:dest.after} : null)
      d.frame = requestAnimationFrame(tick)
    }
    drag.current.frame = requestAnimationFrame(tick)
  }
  function finishDrag(e:PointerEvent<HTMLButtonElement>) {
    const d = drag.current
    if (d?.pointer !== e.pointerId) return
    d.x = e.clientX; d.y = e.clientY
    const dest = dropTarget()
    stopDrag()
    if (!dest || writing.current) return
    const siblings = byParent.get(dest.node.parentId)?.filter(n => !n.archived && n.id !== d.id) ?? []
    const index = siblings.findIndex(n => n.id === dest.node.id) + Number(dest.after)
    void commit({kind:'move',nodeId:d.id,parentId:dest.node.parentId,index}).catch(err => setError(err.message))
  }

  async function openWriting(target:NodeWritingTarget,scene:boolean){
    if(composing.current)throw Error('请先完成当前输入。')
    if(writing.current||sceneProtected||!onOpenWriting)return
    writing.current=true;setBusy(true);setError('')
    try{await onOpenWriting(target,scene)}catch(e){if(alive.current)setError(explain(e));throw e}
    finally{writing.current=false;if(alive.current)setBusy(false)}
  }
  function sceneToNode(nodeId:string){if(composing.current){setError('请先完成当前输入。');return}setSelection(nodeId);setSceneMode(false);setText('');setLevelId('');setLinkedOnly(false);setArchived(false);setFolded(new Set())}
  const closePanel = () => setPanel(undefined)
  const form = {commit,close:closePanel}
  return <dialog className="structure-workspace" ref={dialog} aria-labelledby={titleId}
    onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}
    onCancel={e => {
      if (e.target !== e.currentTarget) return
      e.preventDefault()
      if (!panel && !writing.current && !sceneProtected) onClose()
    }}>
    <header className="structure-bar"><div><h2 id={titleId} tabIndex={-1} ref={heading}>故事骨架</h2>
      <p>{work.title}{template && ' · ' + template.name + ' v' + template.version}</p></div>
      <button disabled={busy || !view} onClick={() => setPanel({kind:'history'})}>结构历史</button>
      <button disabled={busy || sceneProtected} aria-pressed={!sceneMode} onClick={() => setSceneMode(false)}>骨架</button>
      <button disabled={busy || sceneProtected || !template} aria-pressed={sceneMode} onClick={() => setSceneMode(true)}>场序</button>
      <button disabled={busy || !!panel || sceneProtected} onClick={onClose}>关闭</button>
    </header>
    {error && <p className="structure-error" role="alert">{error} <button disabled={busy || !!panel || sceneProtected} onClick={() => setLoad(n => n+1)}>重新读取</button></p>}
    {!view && !error && <p role="status" className="structure-info">正在读取故事骨架…</p>}
    {view && <>
      {sceneMode ? <>
        <div className="structure-toolbar"><label>场景层级 <select aria-label="场景层级" value={sceneLevel}
          disabled={busy || sceneProtected} onChange={e => setSceneLevel(e.target.value)}>
          <option value="">选择本作品的场景层级</option>
          {template?.levels.map(l => <option key={l.id} value={l.id}>{l.name}</option>)}
        </select></label></div>
        {sceneBoard ? <SceneBoard key={JSON.stringify([sceneLevel,sceneStartNode])} data={sceneBoard} initialNodeId={sceneStartNode} initialClueId={initialLocation?.kind==='clue'?initialLocation.clueId??initialLocation.id:undefined} onProtectedChange={protectScene} onCommit={async command => {
          await commit(toNativeSceneAction(project.id,view,sceneLevel,command,usage))
        }} renderAssociations={(nodeId,disabled)=><><button disabled={disabled||busy} onClick={()=>sceneToNode(nodeId)}>在骨架查看此节点</button>{onOpenWriting&&<NodeWritingLinks projectId={project.id} workId={work.id} nodeId={nodeId} disabled={disabled||busy} onOpen={target=>openWriting(target,true)}/>}<StoryUsagePanel projectId={project.id} documentId={work.documentId} nodeId={nodeId} catalog={usage} initialRecordId={nodeId===initialNodeId&&initialLocation?.kind==='sceneCharacter'?initialLocation.id:undefined} initialRecordKind={initialLocation?.kind==='sceneCharacter'?'sceneCharacter':undefined}
          disabled={disabled||busy} onProtectedChange={protectUsage} onCatalog={usageCommitted}/></> } onChapter={openLink}/> : <p className="structure-info">选择模板中的层级，即可按该层级的节点编排场序。</p>}
      </> : <><div className="structure-toolbar">
        <input type="search" aria-label="筛选节点" placeholder="搜索名称、摘要或备注" value={text} onChange={e => setText(e.target.value)}/>
        <select aria-label="筛选层级" value={levelId} onChange={e => setLevelId(e.target.value)}>
          <option value="">全部层级</option>{template?.levels.map(l => <option key={l.id} value={l.id}>{l.name}</option>)}
        </select>
        <button aria-pressed={linkedOnly} onClick={() => setLinkedOnly(!linkedOnly)}>本章关联节点</button>
        <button aria-pressed={archived} onClick={() => setArchived(!archived)}>已归档</button>
      </div>
      <div className="structure-layout"><section className="structure-browser" aria-label="骨架节点">
        <div className="structure-viewbar"><span>{visible.length} 个节点</span>
          <button aria-pressed={!cards} onClick={() => setCards(false)}>树状</button>
          <button aria-pressed={cards} onClick={() => setCards(true)}>卡片</button>
          {!view.nodes.length && <button onClick={() => setPanel({kind:'template'})}>选择模板</button>}
          {rootLevel && <button className="primary" disabled={busy} onClick={() =>
            setPanel({kind:'create',levelId:rootLevel.id,parentId:null})}>新建根节点</button>}
        </div>
        <div ref={choices} className={'structure-rows' + (cards ? ' cards' : '')}>
          {!visible.length && <p className="structure-empty">{!template ? '选择层级模板，即可建立这部作品的故事骨架。' :
            view.nodes.length ? '没有符合条件的节点。' : '可从一个根节点开始。'}</p>}
          {visible.map(({node,depth},i) => {
            const children = byParent.get(node.id)?.some(n => n.archived === archived)
            return <div className="structure-row" key={node.id} data-selected={node.id === selected?.id}
              data-structure-id={node.id} data-drop={drop?.id === node.id ? (drop.after ? 'after' : 'before') : undefined}
              style={cards ? undefined : {paddingInlineStart:Math.min(depth,10)*13}}>
              {!archived && <button disabled={busy} className="structure-grip" type="button" aria-label={'调整位置：' + node.title}
                onPointerDown={e => beginDrag(e,node)} onPointerMove={e => {
                  if (drag.current?.pointer === e.pointerId) { drag.current.x = e.clientX; drag.current.y = e.clientY }
                }} onPointerUp={finishDrag} onPointerCancel={stopDrag} onLostPointerCapture={stopDrag}
                onClick={e => { if (e.detail === 0) setPanel({kind:'move',node}) }}>⠿</button>}
              {!cards && children && !text && !levelId && !linkedOnly && !archived &&
                <button className="fold" aria-label={(folded.has(node.id) ? '展开' : '折叠') + node.title}
                  aria-expanded={!folded.has(node.id)} onClick={() => toggle(node.id)}>{folded.has(node.id) ? '▸' : '▾'}</button>}
              <button type="button" className="node-choice" aria-pressed={node.id === selected?.id}
                onKeyDown={e => rowKeys(e,node,i)} onClick={() => setSelection(node.id)}>
                <small>{levels.get(node.levelId)?.name}</small><span>{node.title}</span>{cards && <p>{node.summary}</p>}
              </button>
            </div>
          })}
        </div></section>
        <section className="structure-detail" aria-label="节点详情" data-entity-kind="storyNode" data-entity-id={selected?.id}>
          {selected ? <>
            <small>{level?.name} · 修订 {selected.revision}</small><h3 data-search-field="title">{selected.title}</h3>
            <div className="structure-actions">{selected.archived ?
              <button disabled={busy || selected.archiveRootId !== selected.id ||
                (!!selected.parentId && !view.nodes.some(n => n.id === selected.parentId && !n.archived))}
                onClick={() => setPanel({kind:'restore',node:selected})}>恢复节点</button> : <>
                <button disabled={busy} onClick={() => setPanel({kind:'update',node:selected})}>编辑节点</button>
                <button disabled={busy||sceneProtected} onClick={()=>{setSceneStartNode(selected.id);setSceneLevel(selected.levelId);setSceneMode(true)}}>打开场景卡</button>
                {nextLevel && <button disabled={busy} onClick={() => setPanel({kind:'create',parentId:selected.id,levelId:nextLevel.id})}>新建子节点</button>}
                <button disabled={busy} onClick={() => setPanel({kind:'move',node:selected})}>移动</button>
                <button disabled={busy} onClick={() => setPanel({kind:'copy',node:selected})}>复制</button>
                <button disabled={busy} onClick={() => setPanel({kind:'archive',node:selected})}>归档</button>
              </>}</div>
            <h4>摘要</h4><p data-search-field="summary">{selected.summary || '—'}</p><h4>备注</h4><p data-search-field="description">{selected.notes || '—'}</p>
            {Object.keys(selected.attributes).length > 0 && <><h4>属性</h4><dl>
              {Object.entries(selected.attributes).map(([k,v]) => <div className="structure-attr" key={k}><dt>{k}</dt><dd data-search-field={'attributes/'+k.replace(/~/g,'~0').replace(/\//g,'~1')}>{v}</dd></div>)}
            </dl></>}
            {!selected.archived&&view.sceneAvailable&&selected.scene?.schema==='vss.scene.v1'&&<SavedSceneFields scene={selected.scene}/>}
            {selected.archived&&selected.scene?.clues.length? <section aria-label="归档节点伏笔"><h4>已保存伏笔</h4><ul>{selected.scene.clues.map(c=><li tabIndex={-1} key={c.id} data-clue-id={c.id} data-located={initialLocation?.kind==='clue'&&(initialLocation.clueId??initialLocation.id)===c.id}>{c.text}{c.targetId&&' → '+(view.nodes.find(n=>n.id===c.targetId)?.title??'目标不可用')}</li>)}</ul></section>:null}
            {selected.archived&&initialLocation?.kind==='sceneCharacter'&&<StoryUsagePanel projectId={project.id} documentId={work.documentId} nodeId={selected.id} catalog={usage} initialRecordId={initialLocation.id} initialRecordKind="sceneCharacter" onProtectedChange={protectUsage} onCatalog={usageCommitted}/>}
            {!selected.archived&&onOpenWriting&&<NodeWritingLinks projectId={project.id} workId={work.id} nodeId={selected.id} disabled={busy} onOpen={target=>openWriting(target,false)}/>}
            <h4>关联正文</h4>
            {links.length ? <ul>{links.map(link => <li key={link.id}>
              <button disabled={busy || !canOpen(link)} onClick={() => openLink(link)}>
                {link.documentId!==work.documentId && (project.manuscriptDocuments?.find(doc=>doc.documentId===link.documentId)?.title ?? '其他小说文稿')+' · '}
                {link.chapterTitle}{link.chapterArchived && '（已归档）'}</button>
              {!selected.archived && link.documentId===work.documentId && <button disabled={busy}
                onClick={() => setPanel({kind:'unlink',linkId:link.id,title:link.chapterTitle})}>解除关联</button>}
            </li>)}</ul> : <p>尚无关联正文。</p>}
            {!selected.archived && <button disabled={busy} onClick={() => setPanel({kind:'link',node:selected})}>关联正文</button>}
          </> : <p className="structure-info">选中节点可查看详情和关联正文。</p>}
        </section>
      </div></>}
      {panel?.kind === 'history' && <StructureHistory projectId={project.id} view={view} close={closePanel}/>}
      {panel?.kind === 'template' && <TemplateForm {...form} view={view}/>}
      {panel?.kind === 'create' && <NodeForm {...form} level={levels.get(panel.levelId)!} parentId={panel.parentId}/>}
      {panel?.kind === 'update' && <NodeForm {...form} node={panel.node} level={levels.get(panel.node.levelId)!} parentId={panel.node.parentId}/>}
      {(panel?.kind === 'move' || panel?.kind === 'copy') && template &&
        <PlacementForm {...form} node={panel.node} template={template} nodes={view.nodes} copy={panel.kind === 'copy'}/>}
      {panel?.kind === 'link' && <LinkForm {...form} node={panel.node} currentId={currentId} work={work} view={view}/>}
      {(panel?.kind === 'archive' || panel?.kind === 'restore') && <StructureForm
        title={panel.kind === 'archive' ? '归档节点' : '恢复节点'} submit={panel.kind === 'archive' ? '确认归档' : '确认恢复'}
        danger={panel.kind === 'archive'} onDismiss={closePanel} onSubmit={() => commit({kind:panel.kind === 'archive' ? 'archive' : 'restore',nodeId:panel.node.id})}>
        <p>{panel.kind === 'archive' ? '归档「' + panel.node.title + '」及其活动子树。正文关联将保留。' :
          '恢复「' + panel.node.title + '」及此次一并归档的子节点。'}</p></StructureForm>}
      {panel?.kind === 'unlink' && <StructureForm title="解除正文关联" submit="确认解除" danger onDismiss={closePanel}
        onSubmit={() => commit({kind:'unlink',linkId:panel.linkId})}><p>解除与「{panel.title}」的关联。正文将保留。</p></StructureForm>}
    </>}
  </dialog>
}
