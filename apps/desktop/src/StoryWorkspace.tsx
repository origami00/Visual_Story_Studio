import { Component, lazy, Suspense, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import type { Project, Work } from './native'
import type { UsageTarget } from './worldbook/types'
import { Icon } from './Icons'
import type { StoryLocation,StoryInitialData } from './search/prepareLocation'
import './storyWorkspace.css'

const Shots = lazy(() => import('./shots/ShotWorkspace').then(m => ({default:m.ShotWorkspace})))
const Boards = lazy(() => import('./boards/BoardWorkspace').then(m=>({default:m.BoardWorkspace})))
const Assets = lazy(() => import('./assets/AssetWorkspace').then(m => ({default:m.AssetWorkspace})))
const Atlas = lazy(() => import('./atlas/AtlasWorkspace').then(m => ({default:m.AtlasWorkspace})))
const Maps = lazy(() => import('./maps/MapWorkspace').then(m => ({default:m.MapWorkspace})))
const Arcs = lazy(() => import('./arcs/ArcWorkspace').then(m => ({default:m.ArcWorkspace})))
const Curves = lazy(() => import('./curves/CurveWorkspace').then(m => ({default:m.CurveWorkspace})))
const Timelines = lazy(() => import('./timelines/TimelineWorkspace').then(m => ({default: m.TimelineWorkspace})))
const Events = lazy(() => import('./events/EventWorkspace').then(m => ({default: m.EventWorkspace})))
const Cast = lazy(() => import('./characters/CharacterPanel').then(m => ({default: m.CharacterPanel})))
const Lore = lazy(() => import('./worldbook/WorldbookPanel').then(m => ({default: m.WorldbookPanel})))
export const storyTools = {
  assets: '视觉资产', maps: '图片地图', atlas:'地理图集', boards:'故事板', shots:'镜头管理',
  arcs: '人物状态与弧光', curves: '故事曲线与分析',
  cast: '人物档案与关系', lore: '世界观与设定集', events: '故事事件与因果网络', timelines: '多世界与时间线',
}
export type StoryTool = keyof typeof storyTools

interface Props {
  tool: StoryTool
  project: Project
  work: Work
  onClose: () => void
  onNavigate: (work:Work, nodeId?:string) => void
  initialLocation?:StoryLocation
  initialWorkId?:string
  initialData?:StoryInitialData
  notice: string
}

// Keep the writer and its active native session mounted if a panel cannot load.
class PanelBoundary extends Component<{children: ReactNode; close: () => void}> {
  state = {failed: false}
  static getDerivedStateFromError() { return {failed:true} }
  render() {
    if (!this.state.failed) return this.props.children
    return <div className="story-panel-message" role="alert">
      故事工具暂时无法显示。请返回写作区，重新打开并核对项目里的记录。
      <button onClick={this.props.close}>返回写作区</button>
    </div>
  }
}

export function StoryWorkspace({tool:initial, project, work, onClose, onNavigate, notice,initialLocation,initialWorkId,initialData}: Props) {
  const [{tool,id,cardId,locationKind},setPage] = useState<{tool:StoryTool;id?:string;cardId?:string;locationKind?:string}>({tool:initial,id:initialLocation?.id,locationKind:initialLocation?.kind})
  const seedData=tool===initial&&id===initialLocation?.id?initialData:undefined
  const ref = useRef<HTMLDialogElement>(null)
  const dirty = useRef(false)
  const composing = useRef(false)
  const [warning, warn] = useState('')
  useLayoutEffect(() => {
    const dialog = ref.current!
    dialog.showModal()
    return () => dialog.close()
  }, [])
  function requestClose() {
    if (composing.current) return
    if (dirty.current) {
      warn('请先保存修改或取消本次编辑。')
      return
    }
    onClose()
  }
  function changed(value:boolean) {
    dirty.current = value
    if (!value) warn('')
  }
  function navigate(tool:StoryTool,id?:string,cardId?:string) {
    if (composing.current || dirty.current) {
      warn('请先保存修改或取消本次编辑。')
      return
    }
    warn('')
    setPage({tool,id,cardId})
  }
  function targetWork(target:UsageTarget) {
    return project.works.find(w=>target.type==='work' ? w.id===target.id
      : target.type==='document' ? w.id===target.workId && w.documentId===target.id
      : target.type==='storyNode' && w.id===target.workId)
  }
  function canJump(target:UsageTarget) {
    return !target.archived && target.projectId===project.id &&
      (target.type==='character' || target.type==='storyEvent' || !!targetWork(target))
  }
  function jump(target:UsageTarget) {
    if (!canJump(target) || dirty.current || composing.current) return
    if (target.type==='character') return navigate('cast',target.id)
    if (target.type==='storyEvent') return navigate('events',target.id)
    const next=targetWork(target)
    if (next) onNavigate(next,target.type==='storyNode' ? target.id : undefined)
  }
  const shared = {projectId:project.id, documentId:work.documentId, onDirtyChange:changed, onClose:requestClose}
  return <dialog className="story-panel" ref={ref} aria-label={storyTools[tool]}
    onCompositionStartCapture={()=>{ composing.current = true }}
    onCompositionEndCapture={()=>{ composing.current = false }}
    onKeyDownCapture={event=>{
      if (event.key==='Escape' && (event.nativeEvent.isComposing || composing.current || event.repeat)) {
        event.preventDefault()
        event.stopPropagation()
      }
    }}
    onCancel={event=>{
      if (event.target !== ref.current) return
      event.preventDefault()
      requestClose()
    }}>
    {(tool==='cast'||tool==='lore') && <header className="story-panel-bar">
      <button onClick={()=>navigate('cast')} aria-pressed={tool==='cast'}><Icon name="people"/>人物</button>
      <button onClick={()=>navigate('lore')} aria-pressed={tool==='lore'}><Icon name="world"/>世界观</button>
      <span title={project.title}>{project.title}</span>
      <button type="button" onClick={requestClose} aria-label="关闭资料面板"><Icon name="close"/></button>
    </header>}
    <PanelBoundary close={onClose}>
      <Suspense fallback={<div className="story-panel-message" role="status">正在打开{storyTools[tool]}…</div>}>
        {tool==='cast' && <Cast key={id} projectId={project.id} documentId={work.documentId}
          initialCharacterId={id} initialWorkId={initialWorkId} initialData={seedData?.cast} onProtectedChange={changed} onInspectLore={key=>navigate('lore',key)}/>}
        {tool==='lore' && <Lore key={id} projectId={project.id} documentId={work.documentId}
          initialEntityId={locationKind==='world'||locationKind==='settingRule'?undefined:id} initialWorldId={locationKind==='world'?id:undefined} initialRuleId={locationKind==='settingRule'?id:undefined} initialData={seedData?.lore} onProtectedChange={changed} canJump={canJump} onJump={jump}/>}
        {tool==='boards' && <Boards {...shared} workId={work.id}
          onOpenShots={(board,card)=>navigate('shots',board,card)}/>}
        {tool==='shots' && <Shots {...shared} workId={work.id} initialBoardId={id} initialCardId={cardId}/>}
        {tool==='assets' && <Assets {...shared} workId={work.id}/>}
        {tool==='atlas' && <Atlas {...shared} workId={work.id}/>}
        {tool==='maps' && <Maps {...shared} workId={work.id}/>}
        {tool==='arcs' && <Arcs {...shared} workId={work.id} workTitle={work.title}/>}
        {tool==='curves' && <Curves {...shared} workId={work.id}
          onOpenNode={node=>{if(!dirty.current && !composing.current) onNavigate(work,node)}}/>}
        {tool==='timelines' && <Timelines {...shared} initialTimelineId={id} initialData={seedData?.timelines}/>}
        {tool==='events' && <Events {...shared} initialEventId={id} initialData={seedData?.events} works={project.works}/>}
      </Suspense>
    </PanelBoundary>
    {(warning || notice) && <div className="story-panel-notice" role="status">{warning || notice}</div>}
  </dialog>
}
