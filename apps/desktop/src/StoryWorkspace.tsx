import { Component, lazy, Suspense, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import type { Project, Work } from './native'
import type { StoryInitialLocation,StoryNavigationConfirm } from './storyLocation'
import type { CurveOrigin } from './curves/CurveEvidence'
import type { DiagnosticLocation } from './narrativeDiagnostics/types'
import type { UsageTarget } from './worldbook/types'
import { Icon } from './Icons'
import type { StoryInitialData } from './search/prepareLocation'
import './storyWorkspace.css'

const WorkRelations=lazy(()=>import('./workRelations/WorkRelations').then(m=>({default:m.WorkRelations})))
const Diagnostics=lazy(()=>import('./narrativeDiagnostics/NarrativeDiagnosticsWorkspace').then(m=>({default:m.NarrativeDiagnosticsWorkspace})))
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
  relations:'作品关系',
  assets: '视觉资产', maps: '图片地图', atlas:'地理图集', boards:'故事板', shots:'镜头管理',
  diagnostics:'结构与叙事诊断',
  arcs: '人物状态与弧光', curves: '故事曲线与分析',
  cast: '人物档案与关系', lore: '世界观与设定集', events: '故事事件与因果网络', timelines: '多世界与时间线',
}
export type StoryTool = keyof typeof storyTools

interface Props {
  tool: StoryTool
  project: Project
  work: Work
  onClose: () => void
  initialLocation?:StoryInitialLocation
  initialWorkId?:string
  initialCastWorkId?:string
  initialData?:StoryInitialData
  onNavigate: (work:Work, nodeId?:string,location?:StoryInitialLocation,confirm?:StoryNavigationConfirm) => void|Promise<void>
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

type StoryPage = {tool:StoryTool;id?:string;cardId?:string;traceEventId?:string;location?:StoryInitialLocation}

export function StoryWorkspace({tool:initial, project, work:activeWork, onClose, onNavigate, notice,initialLocation,initialWorkId,initialCastWorkId,initialData}: Props) {
  const documentHint=initialLocation?.documentId
  const hinted=documentHint?project.works.find(w=>w.documentId===documentHint&&(!initialWorkId||w.id===initialWorkId)):undefined
  const work=documentHint?(hinted??activeWork):initialWorkId&&initialWorkId!==activeWork.id?project.works.find(w=>w.id===initialWorkId)??activeWork:activeWork
  const missingWork=documentHint?!hinted:!!initialWorkId&&!project.works.some(w=>w.id===initialWorkId)
  const [{tool,id,cardId,traceEventId,location},setPage] = useState<StoryPage>({tool:initial,id:initialLocation?.id,location:initialLocation})
  const locationKind=location?.kind
  const seedData=location===initialLocation&&tool===initial&&id===initialLocation?.id?initialData:undefined
  const ref = useRef<HTMLDialogElement>(null)
  const [opened,setOpened]=useState(false)
  const dirty = useRef(false)
  const composing = useRef(false)
  const [curveOrigin,setCurveOrigin]=useState<CurveOrigin>()
  const [warning, warn] = useState('')
  useLayoutEffect(() => {
    const dialog = ref.current!
    dialog.showModal()
    // Mount nested modal tools only after their host is on the top layer.
    // Cached lazy modules otherwise open before the parent layout effect.
    setOpened(true)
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
  function route(next:StoryPage) {
    if (composing.current || dirty.current) {
      warn('请先保存修改或取消本次编辑。')
      return
    }
    warn('')
    setCurveOrigin(undefined)
    setPage(next)
  }
  function navigate(tool:StoryTool,id?:string,cardId?:string) {
    route({tool,id,cardId})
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
  async function locateDiagnostic(target:DiagnosticLocation,confirm?:()=>Promise<DiagnosticLocation|null>){
    if(dirty.current||composing.current)throw new Error('请先完成当前输入或编辑。')
    if(target.projectId!==project.id)throw new Error('关联记录不属于当前项目。')
    const next=target.workId===work.id?work:project.works.find(w=>w.id===target.workId)
    if(!next)throw new Error('关联作品已不可用。')
    if(['node','clue','sceneCharacter'].includes(target.kind)){
      const node=target.nodeId??(target.kind==='node'?target.id:undefined)
      if(!node)throw new Error('关联节点身份缺失。')
      await onNavigate(next,node,target,confirm?async()=>!!await confirm():undefined);return
    }
    const checked=confirm?await confirm():target;if(!checked)return
    if(dirty.current||composing.current)return
    const tool:StoryTool=checked.kind==='characterArc'||checked.kind==='stateChange'?'arcs':checked.kind==='curveSeries'||checked.kind==='curvePoint'?'curves':'events'
    setPage({tool,id:checked.eventId??checked.characterId??checked.id,location:checked})
  }
  const shared = {projectId:project.id, documentId:work.documentId, onDirtyChange:changed, onClose:requestClose}
  return <dialog className="story-panel" ref={ref} aria-label={tool==='diagnostics'?'叙事诊断工具':storyTools[tool]}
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
    {curveOrigin && (tool==='arcs'||tool==='events') && <header className="story-panel-bar"><button type="button" onClick={()=>{
      if(dirty.current||composing.current){warn('请先保存修改或取消本次编辑。');return}
      warn('')
      setPage({tool:'curves',location:{kind:curveOrigin.pointId?'curvePoint':'curveSeries',id:curveOrigin.pointId??curveOrigin.seriesId,seriesId:curveOrigin.seriesId,nodeId:curveOrigin.nodeId}})
    }}>返回曲线采样</button></header>}
    {(tool==='cast'||tool==='lore') && <header className="story-panel-bar">
      <button onClick={()=>navigate('cast')} aria-pressed={tool==='cast'}><Icon name="people"/>人物</button>
      <button onClick={()=>navigate('lore')} aria-pressed={tool==='lore'}><Icon name="world"/>世界观</button>
      <span title={project.title}>{project.title}</span>
      <button type="button" onClick={requestClose} aria-label="关闭资料面板"><Icon name="close"/></button>
    </header>}
    {opened&&<PanelBoundary close={onClose}>
      <Suspense fallback={<div className="story-panel-message" role="status">正在打开{storyTools[tool]}…</div>}>
        {missingWork?<p className="story-panel-message" role="alert">关联作品已不可用，请返回写作区核对。</p>:<>
        {tool==='relations'&&<WorkRelations {...shared} workId={work.id} available={project.works.map(w=>w.id)}
          onOpen={async(id,confirm)=>{
            const target=project.works.find(w=>w.id===id)
            if(!target||composing.current)throw new Error('WORK_RELATION_SCOPE')
            await onNavigate(target,undefined,undefined,confirm)
          }}/>}
        {tool==='diagnostics'&&<Diagnostics {...shared} workId={work.id} onLocate={locateDiagnostic}/>}
        {tool==='cast' && <Cast key={id} projectId={project.id} documentId={work.documentId}
          initialCharacterId={id} initialWorkId={initialCastWorkId} initialData={seedData?.cast} onProtectedChange={changed} onContextTarget={source=>{
            if(source.kind==='event')navigate('events',source.id)
            else if(source.kind==='state')navigate('arcs',source.personId,source.id)
            else jump({projectId:project.id,type:'storyNode',id:source.id,workId:source.workId,worldId:null,name:''})
          }} onInspectLore={key=>navigate('lore',key)}/>}
        {tool==='lore' && <Lore key={id} projectId={project.id} documentId={work.documentId}
          initialEntityId={locationKind==='world'||locationKind==='settingRule'?undefined:id} initialWorldId={locationKind==='world'?id:undefined} initialRuleId={locationKind==='settingRule'?id:undefined} initialEventTraceId={traceEventId} initialData={seedData?.lore} onProtectedChange={changed} canJump={canJump} onJump={jump}/>}
        {tool==='boards' && <Boards {...shared} workId={work.id} initialSearch={seedData?.boards&&location?.boardId?{data:seedData.boards,boardId:location.boardId,cardId:location.id}:undefined}
          onOpenShots={(board,card)=>navigate('shots',board,card)}/>}
        {tool==='shots' && <Shots {...shared} workId={work.id} initialBoardId={id} initialCardId={cardId}/>}
        {tool==='assets' && <Assets {...shared} workId={work.id} initialSearch={seedData?.assets&&location?.assetId?{data:seedData.assets,assetId:location.assetId,versionId:location.id}:undefined}/>}
        {tool==='atlas' && <Atlas {...shared} workId={work.id}/>}
        {tool==='maps' && <Maps {...shared} workId={work.id} initialSearch={seedData?.maps&&location?.mapId&&location?.layerId?{data:seedData.maps,mapId:location.mapId,layerId:location.layerId,markerId:location.id}:undefined}/>}
        {tool==='arcs' && <Arcs key={JSON.stringify(location)} {...shared} workId={work.id} workTitle={work.title} initialCharacterId={location?.characterId??(location?undefined:id)} initialStateId={cardId} initialArcId={location?.kind==='characterArc'?location.id:undefined} initialChangeId={location?.kind==='stateChange'?location.id:undefined}/>}
        {tool==='curves' && <Curves key={JSON.stringify(location)} {...shared} evidenceOrigin={curveOrigin} onEvidence={(target,confirm,origin)=>
          locateDiagnostic(target,async()=>{const fresh=await confirm();if(fresh)setCurveOrigin(origin);return fresh})} workId={work.id} initialSeriesId={location?.seriesId??(location?.kind==='curveSeries'?location.id:undefined)} initialPointId={location?.kind==='curvePoint'?location.id:undefined} initialNodeId={location?.nodeId}
          onOpenNode={node=>{if(!dirty.current && !composing.current) onNavigate(work,node)}}/>}
        {tool==='timelines' && <Timelines {...shared} initialTimelineId={id} initialData={seedData?.timelines} onOpenEvent={id=>navigate('events',id)}
          onOpenNode={(workId,id)=>jump({projectId:project.id,type:'storyNode',id,workId,worldId:null,name:''})}/>}
        {tool==='events' && <Events {...shared} initialData={seedData?.events} initialEventId={location?.eventId??id} initialUsageId={['eventPresentation','incitingIncident'].includes(location?.kind??'')?location?.id:undefined} initialUsageKind={location?.kind==='eventPresentation'||location?.kind==='incitingIncident'?location.kind:undefined} works={project.works} onTrace={event=>route({tool:'lore',traceEventId:event})}/>}
        </>}
      </Suspense>
    </PanelBoundary>}
    {(warning || notice) && <div className="story-panel-notice" role="status">{warning || notice}</div>}
  </dialog>
}
