import { lazy, Suspense, useEffect, useLayoutEffect, useRef, useState, type MouseEvent } from 'react'
import { createRoot } from 'react-dom/client'
import { useWriter } from './useWriter'
import { useEditorReveal } from './useReaderEdit'
import type { FileRecheck } from './FileCompareDialog'
import type { TxtRecheck } from './ExportDialog'
import type { ReaderLocation } from './readerEdit'
import { useProofreading } from './proofreading/useProofreading'
import { useLineJump } from './useLineJump'
import { explain, native, type ChapterDialogKind, type Work } from './native'
import { ChapterDialog } from './ChapterDialog'
import { defaultPreferences, limit, stamp, usePreferences } from './settings'
import { Icon, Mark } from './Icons'
import { CommandList, Dialog, Menu, type Action } from './UI'
import { Library, NewProject, NewWork } from './Library'
import type { StoryInitialLocation } from './storyLocation'
import { StoryWorkspace, storyTools } from './StoryWorkspace'
import { WorkCenter } from './WorkCenter'
import { UpgradeDialog } from './UpgradeDialog'
import { Writing, saveLabels } from './Writing'
import { EditorActivation } from './Desk'
import { useAnnotations } from './reader/useAnnotations'
import { usePromptTasks } from './promptTasks/usePromptTasks'
import { useWritingStats } from './writingStats/useWritingStats'
import {useReviewLocation} from './extensions/useReviewLocation'
import { readWritingActivity } from './writingStats/activity'
import { deferredDialog, deferredPanel } from './deferredDialog'
import type { StructuralChange } from './historyApi'
import type { ScriptSnapshot } from './screenplay'
import { openScreenplay, createScreenplay } from './screenplay/native'
import { DocumentUtilityDialog } from './DocumentUtilityDialog'
import { variantNative, type Catalog as VariantCatalog } from './variants/native'
import {useNodeWritingNavigation} from './structure/useNodeWritingNavigation'
import { AuxiliaryWindow } from './workspaceWindows/AuxiliaryWindow'
import { isAuxiliaryWindow,windowsApi } from './workspaceWindows/api'
import { useWorkspaceLocation } from './workspaceWindows/useWorkspaceLocation'
import type { MergeTarget } from './advancedHistory/native'
import type { SearchMode, SearchNavigationTarget, SearchNavigator } from './search/navigation'
import type { SearchResume } from './search/resume'
import { captureSearchOrigin, verifySearchOrigin, type SearchOrigin, type SearchViewport } from './searchOrigin'
import { restoreViewport } from './Manuscript'
import { editorText } from './lineEndings'
import { sameSearchHit } from './search/navigation'
import { selectProse,selectEntity } from './search/locate'
import type { PreparedLocation } from './search/prepareLocation'
import './studio.css'
import {CommandBar,useBindings} from './commandSettings/CommandBar'
import {actionsFor,bindingFor,withBindings} from './commandSettings/registry'

const WorkspacePanel = deferredDialog('辅助窗口', () => import('./workspaceWindows/WorkspacePanel').then(m => m.WorkspacePanel))
const ProjectCenter = deferredDialog('本机项目中心', () => import('./projectCenter').then(m => m.ProjectCenter))

// Never dismiss into an editable manuscript when a recovery module is
// loading or unavailable. Only the existing leave-project path is safe.
const PendingDrafts = deferredDialog('待恢复草稿', () => import('./PendingDrafts').then(m => m.PendingDrafts),
  ({ writer, onClose }, failed) => <Dialog title="待恢复草稿" close={onClose} busy={!!writer.busy} error={writer.error}>
    {failed ? <p role="alert">无法加载草稿对照。草稿仍保留在项目中，请返回项目库，重启应用后再打开。</p>
      : <p role="status">正在加载草稿对照…</p>}
    <div className="actions"><button data-initial disabled={!!writer.busy} onClick={onClose}>稍后处理并返回项目库</button></div>
  </Dialog>)

const CommandSettings=deferredDialog('自定义常用命令',()=>import('./commandSettings/CommandSettings').then(m=>m.CommandSettings))

const StudioSearchDialog=deferredDialog('项目搜索',()=>import('./search/StudioSearchDialog').then(m=>m.StudioSearchDialog))

const StructureWorkspace = deferredDialog('故事骨架', () => import('./structure/StructureWorkspace').then(m => m.StructureWorkspace))
const Help = deferredPanel(() => import('./Help').then(m => m.Help), (_,failed) =>
  failed ? <p role="alert">未能加载帮助，请关闭后重试。</p> : <p role="status">正在加载帮助…</p>)
const ImportDialog = deferredDialog('导入文稿', () => import('./manuscriptImport/ImportDialog').then(m => m.ImportDialog))
const ExportDialog = deferredDialog('导出作品', () => import('./ExportDialog').then(m => m.ExportDialog))
const FileCompareDialog = deferredDialog('对照外部稿', () => import('./FileCompareDialog').then(m => m.FileCompareDialog))
const BackupDialog = deferredDialog('项目备份与恢复', () => import('./BackupDialog').then(m => m.BackupDialog))
const WorkSearchDialog = deferredDialog('跨章节查找与替换', () => import('./WorkSearchDialog').then(m => m.WorkSearchDialog))
const Extensions = lazy(() => import('./extensions/ExtensionsWorkspace').then(module => ({default: module.ExtensionsWorkspace})))
const Interchange = lazy(() => import('./interchange/InterchangeWorkspace').then(module => ({default: module.InterchangeWorkspace})))
type ScreenplayEditor = typeof import('./screenplay/NativeScreenplay').NativeScreenplay
type DocumentUtility = {kind: 'extensions'} | {kind: 'exchange'; Editor: ScreenplayEditor}
type SearchSession = {mode: SearchMode; origin: SearchOrigin; resume?: SearchResume}

type Popup = 'project' | 'work' | 'commands' | 'help' | 'reset'
const titles = {project:'新建项目',work:'新建作品',commands:'搜索命令',help:'操作与快捷键',reset:'恢复默认布局'}

function Studio() {
  const writer = useWriter()
  const { project, work, chapter, busy, ready, error, saving, blockedExit } = writer
  const bindings=useBindings()
  const [prefs, set] = usePreferences()
  const [popup,show] = useState<Popup>()
  const [intake, setIntake] = useState<{projectId:string;initialName:string;closeRequest:number}>()
  const [focus, solo] = useState(false)
  const [find, search] = useState(false)
  const lineJump = useLineJump(writer, () => search(false))
  const [projectSearch,showProjectSearch]=useState<SearchSession>()
  const [lastSearch,rememberSearch]=useState<SearchResume>()
  const searchEpoch=useRef(0)
  const [located,setLocated]=useState<SearchNavigationTarget>()
  const [searchDestination,setSearchDestination]=useState<PreparedLocation>()
  const [searchOrigin,setSearchOrigin]=useState<SearchOrigin>()
  const returnPoint = useRef<{view: number; viewport: SearchViewport | null} | undefined>(undefined)
  const [workSearch, showWorkSearch] = useState(false)
  const revealEdit = useEditorReveal(writer, writer.field)
  type Recheck = { mode: 'export'; settings: TxtRecheck } | ({ mode: 'compare' } & FileRecheck)
  const [recheck, setRecheck] = useState<Recheck & { view: number; resume: boolean }>()
  const comparePress = useRef<{ x: number; y: number; at: number } | undefined>(undefined)
  const canRecheck = recheck && work && writer.view === recheck.view
  const hasReviewCopy = canRecheck && recheck.mode === 'compare' && !!recheck.copy
  // A view belongs to one editing session. Changing chapters, switching
  // documents or closing the project retires even the in-memory file name.
  useLayoutEffect(() => {
    if (recheck && !canRecheck) setRecheck(undefined)
  }, [recheck, canRecheck])
  const [reset, resetKey] = useState(0)
  const [activation, activate] = useState({ sequence: 0, find: false })
  const [overview, browse] = useState(false)
  const [projectCenter, showProjectCenter] = useState(false)
  const [confirmLoss, askDiscard] = useState(false)
  const [chapterForm, setForm] = useState<{kind:ChapterDialogKind;id:string;offset:number}>()
  const [structure, setStructure] = useState<StructuralChange>()
  const [planning, showStory] = useState(false)
  const [workspaceOpen, showWorkspace] = useState(false)
  const [nodeTarget, targetNode] = useState<string>()
  const [nodeLocation,setNodeLocation]=useState<StoryInitialLocation>()
  const [historyVisible, showHistory] = useState(false)
  const [historyIntent, requestHistory] = useState<'toggle'|'show'|'name'>()
  const annotations = useAnnotations(writer, enterChapter, writer.markHistoryDialog)
  const proof = useProofreading(writer, enterChapter, annotations.openSuggestion)
  const promptTasks=usePromptTasks(writer,enterChapter)
  const writingStats = useWritingStats(writer, writer.markHistoryDialog, readWritingActivity)
  const [script, setScript] = useState<{snapshot:ScriptSnapshot; Editor:ScreenplayEditor; location?:import('./search/screenplayLocation').ScriptLocation}>()
  const [documentUtility, setDocumentUtility] = useState<DocumentUtility>()
  const [utilityDirty, setUtilityDirty] = useState(false)
  const [assembly,setAssembly]=useState<{workId:string;title:string;initial:import('./assembly/model').Catalog;Editor:typeof import('./assembly/AssemblyStudio').AssemblyStudio}>()
  const [variantPanel,setVariantPanel] = useState<{workId:string;title:string;catalog:VariantCatalog;preferredVariantId?:string;Editor:typeof import('./variants/VariantStudio').VariantStudio}>()
  const [advanced,setAdvanced]=useState<{target:MergeTarget;title:string;Editor:typeof import('./advancedHistory/AdvancedMergeStudio').AdvancedMergeStudio}>()
  const [inspection,setInspection]=useState<{projectId:string;Editor:typeof import('./recoveryCopy/PreservationInspector').PreservationInspector}>()
  const [closeScriptRequest, requestScriptClose] = useState(0)
  const quitFromScript = useRef(false)
  const scriptCreate = useRef<{projectId:string;workId:string;title:string;key:string} | undefined>(undefined)
  const [createdScripts, setCreatedScripts] = useState<NonNullable<typeof project>['scripts']>([])
  const scripts = [...(project?.scripts ?? []),...(createdScripts ?? []).filter(d=>project?.works.some(w=>w.id===d.workId) && !project?.scripts?.some(s=>s.documentId===d.documentId))]
  const workScripts = scripts.filter(item=>item.workId===work?.id)
  const workManuscripts = (project?.manuscriptDocuments ?? []).filter(item=>item.workId===work?.id)
  writer.externalClose.current = intake ? () => setIntake(current => current && {...current, closeRequest:current.closeRequest+1})
    : assembly ? ()=>requestScriptClose(n=>n+1) : (script || variantPanel || advanced || inspection) ? () => { quitFromScript.current = true; requestScriptClose(n=>n+1) } : null
  function editScript(documentId?:string) {
    if (!project || busy || writer.composing.current) return
    if (!work || (documentId && !workScripts.some(item=>item.documentId===documentId))) return
    if (!documentId && (scriptCreate.current?.workId !== work.id || scriptCreate.current.projectId!==project.id)) {
      const names=new Set(workScripts.map(d=>d.title))
      let title='剧本'
      for(let n=2;names.has(title);n++)title='剧本 '+n
      scriptCreate.current={projectId:project.id,workId:work.id,title,key:crypto.randomUUID()}
    }
    void writer.openDocument(async()=>{
      const {NativeScreenplay}=await import('./screenplay/NativeScreenplay')
      const snapshot = documentId ? await openScreenplay(project.id,documentId) : work &&
        await createScreenplay(project.id,work.id,scriptCreate.current!.title,scriptCreate.current!.key)
      if (!snapshot || snapshot.projectId!==project.id || snapshot.workId!==work.id ||
          (documentId && snapshot.documentId!==documentId)) throw new Error('无法核对当前剧本。')
      if (!documentId) {
        scriptCreate.current = undefined
        setCreatedScripts(items=>[...(items ?? []),{documentId:snapshot.documentId,workId:snapshot.workId,title:snapshot.title,kind:'screenplay'}])
      }
      quitFromScript.current = false
      setScript({snapshot,Editor:NativeScreenplay})
    })
  }
  function editAssembly(){
    if(!project||!work||busy||writer.composing.current)return
    void writer.openDocument(async()=>{
      const [{AssemblyStudio},{assemblyApi}]=await Promise.all([import('./assembly/AssemblyStudio'),import('./assembly/model')])
      const initial=await assemblyApi.list(project.id,work.id)
      setAssembly({workId:work.id,title:work.title,initial,Editor:AssemblyStudio})
    })
  }
  function editVariants() {
    if (!project || !work || busy || writer.composing.current) return
    void writer.openDocument(async()=>{
      const {VariantStudio}=await import('./variants/VariantStudio')
      const catalog=await variantNative.list(project.id,work.id)
      quitFromScript.current=false
      setVariantPanel({workId:work.id,title:work.title,catalog,Editor:VariantStudio})
    })
  }
  function editAdvanced(){
    if(!project||!work||!chapter||busy||writer.composing.current)return
    void writer.openDocument(async()=>{const {AdvancedMergeStudio}=await import('./advancedHistory/AdvancedMergeStudio');const current=writer.currentDocument();if(!current)return;quitFromScript.current=false;setAdvanced({Editor:AdvancedMergeStudio,title:current.work.title,target:{kind:'novel',workId:current.work.id,documentId:current.work.documentId,chapterId:current.chapterId,expectedRevision:current.work.revision}})})
  }
  const nodeWriting=useNodeWritingNavigation(writer,async destination=>{
    if(!project||!work)throw Error('原作品已不可用。')
    if(destination.kind==='variant'){
      const {VariantStudio}=await import('./variants/VariantStudio')
      setVariantPanel({workId:work.id,title:work.title,catalog:destination.catalog,preferredVariantId:destination.variantId,Editor:VariantStudio})
    }else{const {NativeScreenplay}=await import('./screenplay/NativeScreenplay');setScript({snapshot:destination.snapshot,Editor:NativeScreenplay})}
    quitFromScript.current=false;closeStory()
  },(source,archived)=>{targetNode(source.nodeId);setNodeLocation({kind:source.scene&&!archived?'scene':'node',id:source.nodeId,nodeId:source.nodeId,documentId:source.documentId,archived});showStory(true);writer.markPlanningDialog(true)})
  const hasDrafts = !!project?.drafts?.length || !!project?.creativeDrafts?.length
  const modal = !!intake || proof.visible || lineJump.visible || bindings.customizing || !!documentUtility || annotations.visible || promptTasks.visible || writingStats.visible || workSearch || !!projectSearch || searchDestination?.kind==='story' || !!writer.storyTool || !!popup || !!blockedExit || !!chapterForm || !!structure || hasDrafts || writer.backups || !!writer.upgrade || projectCenter || planning || workspaceOpen || writer.exporting
  useWorkspaceLocation(async request=>{
    if (request.projectId!==project?.id || modal || busy || script || variantPanel || assembly || advanced || inspection || writer.composing.current) return false
    const {workId,documentId,chapterId}=request.target
    return writer.selectWorkspaceTarget(request.projectId,workId,documentId,chapterId,()=>windowsApi.validateLocate(request),enterChapter)
  })
  function showWorkCenter() {
    if (busy || (modal && popup!=='commands') || writer.composing.current || !project) return
    void writer.enterOverview(() => { setSearchDestination(undefined);search(false); solo(false); browse(true) })
  }
  function openProjectCenter() {
    if (!ready || busy || project) return
    writer.clearError()
    showProjectCenter(true)
  }
  function inspectPreservation(projectId:string){
    if(project||busy||writer.composing.current)return
    void writer.run('正在打开只读保全检查',async()=>{
      const {PreservationInspector}=await import('./recoveryCopy/PreservationInspector')
      quitFromScript.current=false;showProjectCenter(false);setInspection({projectId,Editor:PreservationInspector});return true
    })
  }
  function closeProjectCenter() {
    writer.clearError()
    showProjectCenter(false)
  }
  function openProjectSearch(mode:SearchMode, resume?:SearchResume){
    if(!project||!work||!chapter||busy||writer.composing.current||(popup!=='commands'&&modal))return
    const origin = resume ? searchOrigin : captureSearchOrigin(project.id, work, chapter, writer.view, writer.field.current)
    if (!origin || origin.projectId !== project.id || resume && (resume.projectId !== origin.projectId ||
        resume.documentId !== origin.documentId || resume.workId !== origin.workId || resume.mode !== mode)) return
    void writer.openPlanning(()=>{
      show(undefined)
      search(false)
      showProjectSearch({mode, origin, resume})
      writer.markHistoryDialog(true)
    })
  }
  function closeProjectSearch(){searchEpoch.current++;showProjectSearch(undefined);writer.markHistoryDialog(false);writer.clearError()}
  function finishSearchReturn(viewport: SearchViewport | null | undefined) {
    const current = writer.currentDocument()
    if (current && viewport !== undefined) returnPoint.current = {view: current.view, viewport}
    setLocated(undefined)
    setSearchDestination(undefined)
    search(false)
    activateEditor()
  }
  const navigateSearch:SearchNavigator=async(target,confirm,intent)=>{
    if(!projectSearch||!project||!work||!confirm)throw new Error('请从当前搜索结果重新定位。')
    const epoch=searchEpoch.current;let failure:unknown;let checked:SearchNavigationTarget|undefined;let prepared:PreparedLocation|undefined
    let returning: SearchViewport | null | undefined
    const ok=await writer.navigateDocument(async()=>{
      try{
        const { prepareLocation } = await import('./search/prepareLocation').catch(() => {
          throw new Error('无法加载搜索定位工具。请关闭搜索，保存正文后重启应用再试。')
        })
        const current=await confirm()
        const next=await native.refreshProject(project.id)
        const location=await prepareLocation(next,current,work.documentId)
        if (intent === 'origin') {
          const {origin} = projectSearch
          if (current.kind !== 'document' || current.id !== origin.documentId || current.selection ||
              location.kind !== 'prose' || current.context.workId !== origin.workId)
            throw new Error('无法核对搜索前的文档，请重新搜索。')
          returning = await verifySearchOrigin(next, origin)
          location.chapterId = origin.chapterId
        }
        const final=await confirm()
        if (searchEpoch.current !== epoch || !sameSearchHit(target, current) || !sameSearchHit(current, final))
          throw new Error('搜索已取消或目标已变化。')
        checked=final;prepared=location
        const keepChapter = (location.script || location.variant) && location.documentId === work.documentId
        return {project:next,documentId:location.documentId,chapterId:keepChapter ? chapter?.id : location.chapterId}
      }catch(error){failure=error;throw error}
    },()=>{
      if (!prepared || !checked) return
      if (intent === 'origin') {
        closeProjectSearch()
        finishSearchReturn(returning)
        return
      }
      setSearchOrigin(projectSearch.origin)
      browse(prepared.kind === 'work')
      if (prepared.kind === 'prose' || prepared.annotation) activateEditor()
      search(false)
      solo(false)
      setSearchDestination(prepared.kind === 'prose' || prepared.script || prepared.variant || prepared.annotation ? undefined : prepared)
      if (prepared.annotation) annotations.openSearch(prepared.annotation)
      if (prepared.kind === 'structure') {
        setNodeLocation({kind:'node',id:checked.id,nodeId:checked.id,documentId:prepared.documentId})
        targetNode(checked.id)
        showStory(true)
        writer.markPlanningDialog(true)
      }
      if (prepared.kind === 'story') writer.markPlanningDialog(true)
      closeProjectSearch()
      if (prepared.variant) {
        quitFromScript.current = false
        setVariantPanel(prepared.variant)
        setLocated(checked)
      } else if (prepared.script) {
        quitFromScript.current = false
        setLocated(undefined)
        setScript(prepared.script)
      } else setLocated(checked)
    })
    if(!ok)throw failure??new Error('当前正文尚未确认保存，已保留输入。请处理保存或输入法状态后再试。')
  }
  useLayoutEffect(()=>{
    if(!located||located.projectId!==project?.id)return
    let frame=0;let finished=false
    const focus=()=>{if(finished)return;try{
      if(located.kind==='text'||(located.kind==='document'&&!located.selection)){
        const area=writer.field.current;if(!area||!chapter||!area.getClientRects().length||work?.documentId!==(located.context.documentId??located.id))return
        selectProse(area,located,chapter)
      }else if(!selectEntity(located))return
      finished=true;setLocated(undefined)
    }catch(error){finished=true;writer.fail(explain(error));setLocated(undefined)}}
    const observer=new MutationObserver(focus);observer.observe(document.body,{childList:true,subtree:true,attributeFilter:['hidden']});frame=requestAnimationFrame(focus)
    const timeout=setTimeout(()=>{if(!finished){writer.fail('目标视图未能显示准确位置，请重新搜索。');setLocated(undefined)}},20000)
    return()=>{observer.disconnect();cancelAnimationFrame(frame);clearTimeout(timeout)}
  },[located,project?.id,work?.documentId,chapter?.id,writer.view])
  useLayoutEffect(()=>{
    searchEpoch.current++
    setIntake(undefined)
    showProjectSearch(undefined)
    setLocated(undefined)
    setSearchDestination(undefined)
    setSearchOrigin(undefined)
    rememberSearch(undefined)
    returnPoint.current = undefined
    writer.markHistoryDialog(false)
  },[project?.id])
  function closeSearchStory(){setSearchDestination(undefined);writer.markPlanningDialog(false);activateEditor()}
  function returnSearchOrigin(){
    if(!project||!searchOrigin||project.id!==searchOrigin.projectId||busy||modal&&popup!=='commands'||writer.composing.current)return
    let returning: SearchViewport | null | undefined
    void writer.navigateDocument(async () => {
      const next = await native.refreshProject(project.id)
      returning = await verifySearchOrigin(next, searchOrigin)
      return {project: next, documentId: searchOrigin.documentId, chapterId: searchOrigin.chapterId}
    }, () => finishSearchReturn(returning))
  }
  function openStory() {
    if (!work || busy || writer.composing.current || (popup !== 'commands' && modal)) return
    void writer.openPlanning(() => {
      show(undefined)
      search(false)
      browse(false)
      writer.markPlanningDialog(true)
      showStory(true)
    })
  }
  function openDocumentUtility(kind: DocumentUtility['kind']) {
    if (!ready || busy || writer.composing.current || modal && popup !== 'commands') return
    if (kind === 'exchange' && (!project || !work)) return
    void writer.openDocument(async () => {
      const utility: DocumentUtility = kind === 'extensions'
        ? {kind}
        : {kind, Editor: (await import('./screenplay/NativeScreenplay')).NativeScreenplay}
      writer.markHistoryDialog(true)
      show(undefined)
      setDocumentUtility(utility)
    })
  }
  function closeDocumentUtility() {
    if (utilityDirty) return
    writer.markHistoryDialog(false)
    setDocumentUtility(undefined)
    activateEditor()
  }
  const locateExtensionReview=useReviewLocation(writer,closeDocumentUtility)
  function openImportedScript(snapshot: ScriptSnapshot, Editor: ScreenplayEditor) {
    if (!project || !work || snapshot.projectId !== project.id || snapshot.workId !== work.id) return
    setCreatedScripts(items => [...(items ?? []), {
      documentId: snapshot.documentId, workId: snapshot.workId, title: snapshot.title, kind: 'screenplay',
    }])
    writer.markHistoryDialog(false)
    setDocumentUtility(undefined)
    setUtilityDirty(false)
    if (script && quitFromScript.current) {
      quitFromScript.current = false
      setScript(undefined)
      nodeWriting.clear()
      void writer.leave('quit')
    } else {
      setScript({snapshot, Editor})
    }
  }
  function closeStory() {
    setSearchDestination(undefined)
    showStory(false)
    targetNode(undefined)
    setNodeLocation(undefined)
    writer.markPlanningDialog(false)
    activateEditor()
  }
  function startImport(initialName = '') {
    if (!project || busy || intake || writer.composing.current ||
        (modal && popup !== 'commands' && popup !== 'work')) return
    // Preserve the new-work form, including its command ID, under this dialog.
    void writer.openDocument(async () => {
      setIntake({projectId:project.id,initialName,closeRequest:0})
    })
  }
  function finishImport(count:number) {
    setIntake(undefined)
    dismiss()
    setSearchDestination(undefined)
    setLocated(undefined)
    search(false)
    activateEditor()
    writer.notice('已导入新作品，共 ' + count + ' 章。')
  }
  function showExport() {
    openReview('export')
  }
  // Returning to the editor can expose a preference or command under the
  // button before its second press. The browser's click count distinguishes
  // that press from a new gesture, including a new word selection.
  function guardCompareExit(event: MouseEvent) {
    if (event.button !== 0 || !event.detail) return
    if (event.detail === 1) {
      comparePress.current = writer.comparing && event.type === 'click' && (event.target as Element).closest('button')
        ? { x: event.clientX, y: event.clientY, at: event.timeStamp } : undefined
    } else if (comparePress.current && !writer.comparing) {
      event.preventDefault()
      event.stopPropagation()
    }
  }
  function openReview(mode: Recheck['mode']) {
    if (!work || busy || (modal && popup !== 'commands')) return
    if (hasReviewCopy) setRecheck(undefined)
    else if (recheck?.resume) setRecheck({ ...recheck, resume: false })
    void writer.prepareExport(mode)
  }
  function closeReview() {
    setRecheck(undefined)
    writer.finishExport()
  }
  function revealReview(updated: Work, target: ReaderLocation, plan?: Recheck) {
    if (plan) setRecheck({ ...plan, view: writer.currentDocument()!.view, resume: false })
    returnPoint.current = undefined
    setLocated(undefined)
    revealEdit(updated, target)
    enterChapter()
  }
  function editReview(target: ReaderLocation, plan: Recheck, current: () => boolean) {
    if (!work) return Promise.resolve(false)
    return writer.editExport(work, target, current, () => revealReview(work, target, plan))
  }
  function stepAdoption(redo: boolean) {
    if (busy || modal || overview || writer.composing.current || document.querySelector('dialog[open]')) return
    writer.stepAdoption(redo, revealReview)
  }
  function historyAction(intent:'toggle'|'name') {
    if (!work || busy || writer.composing.current ||
        (popup !== 'commands' && (modal || document.querySelector('dialog[open]')))) return
    solo(false)
    browse(false)
    search(false)
    requestHistory(intent==='toggle' && (overview || focus) ? 'show' : intent)
  }
  function confirmStructure() {
    if (!writer.undo || busy || writer.composing.current) return
    writer.clearError()
    setStructure(writer.undo)
    writer.markHistoryDialog(true)
  }
  function dismissStructure() {
    setStructure(undefined)
    writer.markHistoryDialog(false)
    writer.clearError()
  }
  function activateEditor(find = false) {
    browse(false)
    activate(last => ({ sequence: last.sequence + 1, find }))
  }
  useLayoutEffect(() => {
    // An exact search destination owns its own focus and selection.
    if (!work || overview || located) return
    const frame = requestAnimationFrame(() => {
      const point = returnPoint.current
      returnPoint.current = undefined
      if (point && writer.currentDocument()?.view === point.view) {
        // A linked view can still own the original selection after the
        // author focuses another pane. Never expose a hidden or retired one.
        const pane = point.viewport?.pane
        const previous = pane && document.querySelector<HTMLTextAreaElement>(
          `[data-pane="${CSS.escape(pane)}"] textarea.prose`)
        const area = previous && previous.clientWidth && !previous.closest('[hidden],[inert]') &&
          previous.dataset.view === String(point.view) && previous.dataset.document === chapter?.id
          ? previous : writer.field.current
        if (!area || !chapter || area.dataset.document !== chapter.id || area.dataset.view !== String(point.view) ||
            !area.clientWidth || writer.composing.current || document.querySelector('dialog[open]') ||
            area.value !== editorText(chapter.text)) return
        area.focus({preventScroll:true})
        if (document.activeElement !== area || writer.field.current !== area || area.readOnly) return
        restoreViewport(area, point.viewport)
        if (!point.viewport) writer.notice('原章正文已变化或无法核对，已回到章首。')
        return
      }
      const box = activation.find && document.querySelector<HTMLInputElement>('.find-bar input')
      if (box) { box.focus(); box.select() }
      else writer.field.current?.focus({preventScroll:true})
    })
    return () => cancelAnimationFrame(frame)
  }, [activation, overview, work?.documentId, chapter?.id, writer.field])
  function open(kind:Popup) {
    if (busy || writer.composing.current) return
    writer.clearError()
    show(kind)
  }
  function dismiss() {
    writer.clearError()
    show(undefined)
  }
  function create() { open(project?'work':'project') }
  function visit(id: string) {
    setSearchDestination(undefined)
    if (work?.documentId === id) activateEditor()
    else void writer.select(id, () => { search(false); activateEditor() })
  }
  function enterChapter() {
    search(false)
    activateEditor()
  }
  function visitChapter(id:string) {
    if (writer.composing.current || busy) return
    if (chapter?.id === id) enterChapter()
    else void writer.selectChapter(id, enterChapter)
  }
  function chapterAction(kind:ChapterDialogKind, id=chapter?.id) {
    if (!id || !work || busy || writer.composing.current) return
    writer.clearError()
    setForm({kind,id,offset:writer.field.current?.selectionStart ?? 0})
  }
  function dismissChapter() {
    writer.markChapterName(false)
    writer.clearError()
    setForm(undefined)
    if (!overview) activateEditor()
  }
  function moveChapter(id:string,index:number) {
    void writer.editChapter(id,{kind:'move',index},enterChapter)
  }
  const active = work?.chapters.filter(c=>!c.archived) ?? []
  const index = active.findIndex(c=>c.id===chapter?.id)
  function jump(delta:number) {
    const target = active[index + delta]
    if (target) visitChapter(target.id)
  }
  function focusWriting() {
    if (writer.composing.current || !work) return
    solo(!focus)
    activateEditor()
  }
  function findInText(next:boolean) {
    if (!work) return
    search(next)
    activateEditor(next)
  }
  function openWorkSearch() {
    if (!work || busy || writer.composing.current) return
    showWorkSearch(true)
    writer.markHistoryDialog(true)
  }
  function closeWorkSearch() {
    showWorkSearch(false)
    writer.markHistoryDialog(false)
  }
  function locateWorkHit(id:string, start:number, end:number) {
    void writer.selectChapter(id, () => {
      search(false)
      activateEditor()
      requestAnimationFrame(() => {
        const field = writer.field.current
        if (field?.dataset.document === id) { field.focus(); field.setSelectionRange(start, end) }
      })
    })
  }
  function leaveProject() {
    void writer.leave('library')
  }
  useEffect(()=>{
    if (!project) {
      showWorkspace(false)
      setCreatedScripts([])
      scriptCreate.current=undefined
      browse(false); search(false); solo(false); askDiscard(false); setForm(undefined)
      showHistory(false); requestHistory(undefined); setStructure(undefined)
      showStory(false); writer.markPlanningDialog(false)
    }
    if (project) showProjectCenter(false)
    document.title = (chapter ? chapter.title + ' · ' : '') + (work?.title ? work.title + ' · ' : '') + (project ? project.title + ' · ' : '') + 'Visual Story Studio'
  },[project?.id, work?.id, chapter?.title])
  useEffect(()=>{ if(!blockedExit) askDiscard(false) },[blockedExit])

  function reviewManuscript() {
    if (!overview && (!modal || popup === 'commands')) proof.open()
  }
  const documents: Action[] = [
    {command:'writing.proof',label:'文稿校对',icon:'checkCircle',execute:reviewManuscript,disabled:!work||overview},
    {command:'writing.prompt' as const,label:'生成提示任务',icon:'document',execute:()=>requestAnimationFrame(()=>promptTasks.open('create')),disabled:!work||overview},
    ...(workManuscripts.length>1 ? workManuscripts.map((item,index)=>({
      label:'小说文稿 · '+item.title+(workManuscripts.some((x,i)=>i!==index && x.title===item.title)?' · '+(index+1):''),
      icon:'document' as const, checked:item.documentId===work?.documentId, execute:()=>visit(item.documentId),
    })) : []),
    {command:'writing.extensions' as const,label:'本章扩展',icon:'layers',execute:()=>openDocumentUtility('extensions')},
    {label:'从文件导入剧本',icon:'folderOpen',execute:()=>openDocumentUtility('exchange')},
    {command:'writing.merge' as const,label:'高级版本',icon:'history',execute:editAdvanced,disabled:!chapter},
    {command:'writing.variants' as const,label:'正文变体',icon:'layers',execute:editVariants},
    {command:'writing.assembly' as const,label:'跨版本组稿',icon:'document',execute:editAssembly},
    {label:'新建剧本',icon:'filePlus',execute:()=>editScript()},
    ...workScripts.map((item,index)=>({
      label:'打开剧本 · '+item.title+(workScripts.some((x,i)=>i!==index && x.title===item.title)?' · '+(index+1):''),
      icon:'document' as const, separate:index===0, execute:()=>editScript(item.documentId),
    })),
  ]
  const file: Action[] = [
    {label:project?'新建作品':'新建项目',icon:project?'filePlus':'folderPlus',key:'Ctrl N',execute:create,disabled:!ready},
    ...(!project ? [
      {label:'管理扩展',icon:'layers' as const,execute:()=>openDocumentUtility('extensions'),disabled:!ready},
      {label:'打开项目',icon:'folderOpen' as const,key:'Ctrl O',execute:()=>void writer.open(native.open),disabled:!ready},
      {command:'library.center' as const,label:'本机项目中心',icon:'layers' as const,execute:openProjectCenter,disabled:!ready},
    ] : []),
    ...(work ? [
      {label:'保存正文',icon:'save' as const,key:'Ctrl S',execute:()=>void writer.saveNow(), separate:true},
      {command:'writing.nameVersion' as const,label:'创建命名版本',icon:'tag' as const,key:'Ctrl Alt S',execute:()=>historyAction('name')},
      {command:'writing.export' as const,label:'导出作品',icon:'download' as const,key:'Ctrl Shift E',execute:showExport},
      {command:'writing.compareFile' as const,label:'对照外部稿',icon:'splitY' as const,execute:()=>openReview('compare')},
      {label:'另存本章副本',icon:'download' as const,key:'Ctrl Shift S',execute:()=>void writer.exportDraft()},
    ] : []),
    ...(project ? [
      {command:'project.import' as const,label:'导入文稿',icon:'document' as const,execute:()=>startImport()},
      {command:'project.works' as const,label:'作品管理',icon:'layers' as const,execute:showWorkCenter},
      ...(work?[{command:'project.relations' as const,label:storyTools.relations,icon:'graph' as const,execute:()=>void writer.enterStory('relations')}]:[]),
      {command:'project.backups' as const,label:'项目备份与恢复',icon:'download' as const,execute:()=>void writer.prepareBackups()},
    ] : []),
    ...(project ? [{label:'关闭项目',icon:'folder' as const, separate:true, execute:leaveProject}] : []),
    {label:'退出 vss',icon:'close',key:'Alt F4',execute:()=>void native.requestExit().catch(e=>writer.fail(explain(e))),separate:true},
  ]
  const chapterActions:Action[] = [
    {label:'新建章节',icon:'filePlus',key:'Ctrl Shift N',execute:()=>chapterAction('create')},
    {label:'重命名章节',icon:'pencil',key:'F2',execute:()=>chapterAction('rename')},
    {label:'从光标拆分',icon:'splitY',key:'Ctrl Shift Enter',execute:()=>chapterAction('split'),disabled:overview},
    {label:'合并到上一章',icon:'merge',execute:()=>chapterAction('merge'),disabled:index<1},
    {label:'上一章',icon:'chevronLeft',key:'Alt PgUp',execute:()=>jump(-1),disabled:index<1,separate:true},
    {label:'下一章',icon:'chevronRight',key:'Alt PgDn',execute:()=>jump(1),disabled:index===active.length-1},
    {command:'writing.goToLine',label:'转到行列',icon:'pinView',key:'Ctrl G',execute:()=>lineJump.open(),disabled:overview},
    {label:'本章上移',icon:'up',execute:()=>chapter && moveChapter(chapter.id,index-1),disabled:index<1,separate:true},
    {label:'本章下移',icon:'down',execute:()=>chapter && moveChapter(chapter.id,index+1),disabled:index===active.length-1},
    {label:'移入回收站',icon:'trash',execute:()=>chapterAction('archive'),disabled:active.length<2,separate:true},
    {label:writer.undo ? (writer.undo.redo?'重做':'撤销')+writer.undo.name : '撤销章节操作',icon:writer.undo?.redo?'redo':'undo',
      key:'Ctrl Alt Z',execute:confirmStructure,disabled:!writer.undo,separate:true},
  ]
  const story:Action[]=[
    {command:'story.structure' as const,label:'故事骨架',icon:'layers',execute:openStory,disabled:!work},
    {command:'story.cast' as const,label:storyTools.cast,icon:'people',execute:()=>void writer.enterStory('cast')},
    {command:'story.lore' as const,label:storyTools.lore,icon:'world',execute:()=>void writer.enterStory('lore')},
    {command:'story.events' as const,label:storyTools.events,icon:'graph',execute:()=>void writer.enterStory('events')},
    {command:'story.arcs' as const,label:storyTools.arcs,icon:'people',execute:()=>void writer.enterStory('arcs')},
    {command:'story.curves' as const,label:storyTools.curves,icon:'curve',execute:()=>void writer.enterStory('curves')},
    {command:'story.diagnostics' as const,label:storyTools.diagnostics,icon:'graph',execute:()=>void writer.enterStory('diagnostics')},
    {command:'story.timelines' as const,label:storyTools.timelines,icon:'clockLine',execute:()=>void writer.enterStory('timelines')},
  ]
  const visual:Action[]=[
    {command:'visual.assets' as const,label:storyTools.assets,icon:'image',execute:()=>void writer.enterStory('assets')},
    {command:'visual.boards' as const,label:storyTools.boards,icon:'grid',execute:()=>void writer.enterStory('boards')},
    {command:'visual.shots' as const,label:storyTools.shots,icon:'film',execute:()=>void writer.enterStory('shots')},
    {command:'visual.maps' as const,label:storyTools.maps,icon:'map',execute:()=>void writer.enterStory('maps')},
    {command:'visual.atlas' as const,label:storyTools.atlas,icon:'map',execute:()=>void writer.enterStory('atlas')},
  ]
  const view:Action[]=[
    {command:'workspace.windows' as const,label:'辅助窗口',icon:'layers',execute:()=>{
      if (project && work && chapter && !busy && !writer.composing.current && (!modal || popup==='commands')) showWorkspace(true)
    },disabled:!project || !work || !chapter},
    {command:'writing.focus' as const,label:'专注写作',icon:'focus',key:'Alt Shift F',execute:focusWriting,checked:focus,disabled:!work},
    {command:'writing.find' as const,label:'在正文中查找',icon:'search',key:'Ctrl F',execute:()=>findInText(true),disabled:!work},
    {command:'writing.annotation' as const,label:'书签与批注',icon:'tag',execute:()=>requestAnimationFrame(annotations.open),disabled:!work||overview},
    {command:'writing.promptHistory' as const,label:'提示任务记录',icon:'document',execute:()=>requestAnimationFrame(()=>promptTasks.open('review')),disabled:!work||overview},
    {command:'writing.stats' as const,label:'写作统计',icon:'book',execute:()=>requestAnimationFrame(writingStats.open),disabled:!work},
    {command:'project.search' as const,label:'项目搜索与引用',icon:'search',execute:()=>openProjectSearch('literal'),disabled:!work},
    {command:'project.semantic' as const,label:'跨作品与世界关系检索',icon:'search',execute:()=>openProjectSearch('semantic'),disabled:!work},
    {command:'project.resumeSearch',label:'继续上次搜索',icon:'search',execute:()=>lastSearch&&openProjectSearch(lastSearch.mode,lastSearch),
      disabled:!work||!lastSearch||!searchOrigin||lastSearch.projectId!==project?.id},
    {command:'project.returnFromSearch',label:'返回搜索前文档',icon:'chevronLeft',execute:returnSearchOrigin,disabled:!searchOrigin||searchOrigin.projectId!==project?.id},
    {command:'writing.search' as const,label:'跨章节查找与替换',icon:'search',execute:openWorkSearch,disabled:!work},
    {label:'增大字号',icon:'plus',key:'Ctrl +',execute:()=>set({font:limit(prefs.font+1,14,30)}),disabled:!work||prefs.font>=30,separate:true},
    {label:'减小字号',icon:'minus',key:'Ctrl −',execute:()=>set({font:limit(prefs.font-1,14,30)}),disabled:!work||prefs.font<=14},
    {command:'app.appearance' as const,label:prefs.light?'切换深色主题':'切换浅色主题',icon:prefs.light?'moon':'sun',execute:()=>set({light:!prefs.light})},
    {label:'恢复默认布局',icon:'reset',execute:()=>open('reset'),disabled:!work,separate:true},
    {command:'writing.history' as const,label:'版本历史',icon:'history',key:'Ctrl H',execute:()=>historyAction('toggle'),checked:historyVisible&&!overview,disabled:!work},
  ]
  function customize(){
    if(busy||!ready||writer.composing.current||modal&&popup!=='commands')return
    writer.markHistoryDialog(true)
    bindings.show(true)
  }
  function finishCustomizing(){
    bindings.show(false)
    writer.markHistoryDialog(false)
  }
  const help:Action[]=[
    {command:'app.commands' as const,label:'搜索命令',icon:'search',key:'F3',execute:()=>open('commands')},
    {command:'app.help' as const,label:'操作与快捷键',icon:'keyboard',key:'F1',execute:()=>open('help')},
    {label:'自定义常用命令',icon:'keyboard',execute:customize,disabled:!ready},
  ]
  const commandList:Action[]=[...file,...(work?[...chapterActions,...documents,...story,...visual]:[]),...view,help[1],help[2]]
  const present=(actions:Action[])=>withBindings(actions,bindings.profile.settings)
  const activeCommands=actionsFor(present([...commandList,help[0]]),
    !project?'项目库':!work?'项目':overview?'总览':'正文')
  useEffect(()=>{
    // Native dialogs and menus can stop bubbling. A browser reload may not
    // discard the manuscript or a pending version name in any of them.
    function preventReload(e:KeyboardEvent) {
      if (e.code==='F5' || (e.ctrlKey && ['KeyR','KeyP','KeyW'].includes(e.code))) e.preventDefault()
    }
    // One explicit adoption owns the next undo in its editor only. Capture
    // it before a linked pane or the browser tries to undo an unrelated edit.
    function adoptionKey(e: KeyboardEvent) {
      if (!writer.adoptionStep || !writer.field.current || e.target !== writer.field.current ||
          e.defaultPrevented || !(e.ctrlKey || e.metaKey) || e.altKey || e.isComposing || e.keyCode === 229 ||
          writer.composing.current || modal || busy || overview || !ready || document.querySelector('dialog[open]')) return
      const redo = e.code === 'KeyY' && !e.shiftKey || e.code === 'KeyZ' && e.shiftKey
      if (redo ? writer.adoptionStep !== 'redo' : e.code !== 'KeyZ' || writer.adoptionStep !== 'undo') return
      e.preventDefault()
      e.stopPropagation()
      if (!e.repeat) stepAdoption(redo)
    }
    function onKey(e:KeyboardEvent) {
      const code=e.code
      const composing = writer.composing.current || e.isComposing || e.keyCode === 229
      if (script || variantPanel || assembly || advanced || inspection) return
      if (e.ctrlKey && ['KeyR','KeyP','KeyW'].includes(code) || code==='F5') {
        e.preventDefault()
        if (e.ctrlKey && code==='KeyW' && project && !busy && !modal && !composing && !e.repeat && !document.querySelector('dialog[open]'))
          leaveProject()
        return
      }
      if (script || modal || busy || !ready || composing ||
        document.querySelector('dialog[open]') || (e.target as HTMLElement)?.closest?.('.menu-list')) return
      if(!(e.target as HTMLElement)?.closest?.('input,select,textarea:not(.prose),[contenteditable],.desk-menu')){
        const extra=bindingFor(e,bindings.profile.settings,activeCommands)
        if(extra){e.preventDefault();extra.execute();return}
      }
      let execute:(()=>void)|undefined
      if (code==='F1') execute=help[1].execute
      if (code==='F3' || (e.ctrlKey && code==='KeyK')) execute=help[0].execute
      if (e.ctrlKey && code==='KeyN') execute=work && e.shiftKey ? ()=>chapterAction('create') : create
      if (e.ctrlKey && code==='KeyO' && !project) execute=()=>void writer.open(native.open)
      if (work) {
        if (code==='F2') execute=()=>chapterAction('rename')
        if (e.ctrlKey && e.shiftKey && code==='Enter' && !overview) execute=()=>chapterAction('split')
        if (e.altKey && code==='PageUp') execute=()=>jump(-1)
        if (e.altKey && code==='PageDown') execute=()=>jump(1)
        if (e.ctrlKey && code==='KeyS') execute=e.altKey?()=>historyAction('name'):e.shiftKey?()=>void writer.exportDraft():()=>void writer.saveNow()
        if (e.ctrlKey && !e.altKey && !e.shiftKey && code==='KeyH') execute=()=>historyAction('toggle')
        if (e.ctrlKey && e.altKey && code==='KeyZ') execute=confirmStructure
        if (e.ctrlKey && e.shiftKey && !e.altKey && code==='KeyE') execute=showExport
        if (e.ctrlKey && code==='KeyF') execute=()=>findInText(true)
        if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && !overview && code==='KeyG' &&
            !(e.target as HTMLElement)?.closest?.('input,select,textarea:not(.prose),[contenteditable]'))
          execute=()=>lineJump.open()
        if (e.ctrlKey && ['Equal','NumpadAdd'].includes(code)) execute=()=>set({font:limit(prefs.font+1,14,30)})
        if (e.ctrlKey && ['Minus','NumpadSubtract'].includes(code)) execute=()=>set({font:limit(prefs.font-1,14,30)})
        if (e.altKey && e.shiftKey && code==='KeyF') execute=focusWriting
        if (code==='Escape' && !e.defaultPrevented && !document.querySelector('.desk-menu')) {
          if (find) execute=()=>findInText(false)
          else if (focus) execute=focusWriting
        }
      }
      if (execute) { e.preventDefault(); if (!e.repeat) execute() }
    }
    window.addEventListener('keydown',preventReload,true)
    window.addEventListener('keydown',adoptionKey,true)
    window.addEventListener('keydown',onKey)
    return ()=>{
      window.removeEventListener('keydown',preventReload,true)
      window.removeEventListener('keydown',adoptionKey,true)
      window.removeEventListener('keydown',onKey)
    }
  })

  if (assembly && project) return <div className="studio" data-theme={prefs.light?'light':'dark'}>
    <assembly.Editor projectId={project.id} workId={assembly.workId} title={assembly.title} initial={assembly.initial}
      closeRequest={closeScriptRequest} onClose={quit=>{setAssembly(undefined);if(quit)void writer.leave('quit')}}/>
  </div>
  if(inspection&&!project)return <div className="studio" data-theme={prefs.light?'light':'dark'}>
    <inspection.Editor projectId={inspection.projectId} closeRequest={closeScriptRequest} onClose={()=>{
      setInspection(undefined)
      if(quitFromScript.current){quitFromScript.current=false;void writer.leave('quit')}
      else showProjectCenter(true)
    }}/>
  </div>
  if (advanced && project) return <div className="studio" data-theme={prefs.light?'light':'dark'}>
    <advanced.Editor projectId={project.id} target={advanced.target} title={advanced.title} closeRequest={closeScriptRequest} onFinished={async outcome=>{
      if(outcome.kind==='novel')writer.acceptMergeWork(outcome.work,outcome.chapterId)
      else {const {VariantStudio}=await import('./variants/VariantStudio');const catalog=await variantNative.list(project.id,outcome.variant.workId);setVariantPanel({workId:outcome.variant.workId,title:advanced.title,catalog,preferredVariantId:outcome.variant.id,Editor:VariantStudio})}
      setAdvanced(undefined)
      if(quitFromScript.current){quitFromScript.current=false;nodeWriting.clear();setVariantPanel(undefined);void writer.leave('quit')}
    }}/>
  </div>
  if (variantPanel && project) return <div className="studio" data-theme={prefs.light?'light':'dark'}>
    <variantPanel.Editor projectId={project.id} workId={variantPanel.workId} title={variantPanel.title} initial={variantPanel.catalog} preferredVariantId={variantPanel.preferredVariantId}
      onScriptsChanged={async()=>{await writer.reloadProject();setCreatedScripts([])}}
      onScript={async snapshot=>{
        if(!work || snapshot.projectId!==project.id || snapshot.workId!==variantPanel.workId || snapshot.workId!==work.id)
          throw Error('SCRIPT_LINK_INVALID')
        const {NativeScreenplay}=await import('./screenplay/NativeScreenplay')
        setCreatedScripts(items=>[...(items??[]).filter(d=>d.documentId!==snapshot.documentId),
          {documentId:snapshot.documentId,workId:snapshot.workId,title:snapshot.title,kind:'screenplay'}])
        setVariantPanel(undefined)
        if(quitFromScript.current){quitFromScript.current=false;nodeWriting.clear();void writer.leave('quit');return}
        setScript({snapshot,Editor:NativeScreenplay})
      }}
      onAdvanced={async target=>{if(target.workId!==variantPanel.workId)throw Error('MERGE_TARGET_MISMATCH');const {AdvancedMergeStudio}=await import('./advancedHistory/AdvancedMergeStudio');setAdvanced({target,title:variantPanel.title,Editor:AdvancedMergeStudio})}}
      closeRequest={closeScriptRequest} onClose={()=>{
        setVariantPanel(undefined)
        if (quitFromScript.current) {quitFromScript.current=false;nodeWriting.clear();void writer.leave('quit')}
        else void nodeWriting.close()
      }}/>
  </div>
  if (script) return <div className="studio" data-theme={prefs.light?'light':'dark'}>
    <script.Editor key={script.snapshot.documentId} initial={script.snapshot} initialLocation={script.location}
      closeRequest={closeScriptRequest} onImported={snapshot=>openImportedScript(snapshot,script.Editor)} onClose={()=>{
        setScript(undefined)
        if (quitFromScript.current) { quitFromScript.current=false; nodeWriting.clear();void writer.leave('quit') }
        else void nodeWriting.close()
      }}/>
  </div>
  return <div className={'studio' + (focus?' focused':'')} data-theme={prefs.light?'light':'dark'}
    onMouseDownCapture={guardCompareExit} onDoubleClickCapture={guardCompareExit}
    onPointerDownCapture={e=>{
      if (writer.composing.current && (e.target as HTMLElement).closest('button,select,summary')) {
        e.stopPropagation(); e.preventDefault()
      }
      // Pointerdown has no click count and can start a drag or activate a
      // linked pane before mousedown. Suppress only that early propagation
      // near the last release. Leave the browser's mouse events intact so
      // a genuine first click can still focus, select text or run a command.
      const last = comparePress.current
      if (last && !writer.comparing && e.pointerType === 'mouse' && e.button === 0 &&
          e.timeStamp - last.at < 800 && Math.abs(e.clientX - last.x) <= 4 && Math.abs(e.clientY - last.y) <= 4) {
        e.stopPropagation()
      }
    }}
    onClickCapture={e=>{
      guardCompareExit(e)
      if (writer.composing.current && (e.target as HTMLElement).closest('button,select,summary')) {
        e.stopPropagation();e.preventDefault()
      }
    }}>
    {!focus && <header className="topbar">
      <button className="brand" aria-label="项目库" title={project?'关闭当前项目并返回项目库':'项目库'}
        onClick={()=>project?leaveProject():void writer.refreshLibrary()} disabled={!!busy}>
        <Mark/><b>vss</b></button>
      <Menu title="文件" commands={present(file)} busy={!!busy}/>
      {work && <Menu title="章节" commands={present(chapterActions)} busy={!!busy}/>}
      {work && <Menu title="文稿" commands={present(documents)} busy={!!busy}/>}
      {work && <Menu title="故事" commands={present(story)} busy={!!busy}/>}
      {work && <Menu title="视觉" commands={present(visual)} busy={!!busy}/>}
      <Menu title="视图" commands={present(view)} busy={!!busy}/>
      <Menu title="帮助" commands={present(help)} busy={!!busy}/>
      {project && <nav aria-label="工作区">
        <button aria-pressed={overview || !work} onClick={showWorkCenter} disabled={!!busy}><Icon name="layers" size={14}/>总览</button>
        <button aria-pressed={!!work && !overview} onClick={()=>work?activateEditor():create()}><Icon name="pen" size={14}/>写作</button>
      </nav>}
      {project && <button className="tool backup-entry" aria-label="项目备份" data-testid="open-backup"
        title="项目备份与恢复" disabled={!!busy} onClick={()=>void writer.prepareBackups()}><Icon name="saved" size={15}/></button>}
      {work && <div className="version-actions">
        <button data-testid="open-story" onClick={openStory} disabled={!!busy}><Icon name="layers" size={15}/>故事骨架</button>
        <button className="work-export" data-testid="open-export" aria-label="导出作品"
          title={'导出「' + work.title + '」　Ctrl+Shift+E'} onClick={showExport} disabled={!!busy}>
          <Icon name="download" size={15}/><span>导出作品</span>
        </button>
        <button data-testid="open-history" title="版本历史　Ctrl+H" aria-pressed={historyVisible && !overview}
          onClick={()=>historyAction('toggle')} disabled={!!busy}><Icon name="history" size={15}/>版本历史</button>
        <button className="tool" aria-label="创建命名版本" title="创建命名版本　Ctrl+Alt+S"
          onClick={()=>historyAction('name')} disabled={!!busy}><Icon name="tag" size={15}/></button>
        {writer.undo && <button data-testid="structure-undo" className="revert-structure" disabled={!!busy}
          title={(writer.undo.redo?'重做':'撤销') + writer.undo.name + '　Ctrl+Alt+Z'} onClick={confirmStructure}>
          <Icon name={writer.undo.redo?'redo':'undo'} size={15}/>{writer.undo.redo?'重做':'撤销'}章节操作</button>}
      </div>}
      <span className="spacer"/>
      {project && <div className="header-project" title={project.path}>
        <Icon name="folder" size={14}/><span>{project.title}</span>
      </div>}
      <button className="tool" aria-label="搜索命令" title="搜索命令　F3" onClick={()=>open('commands')}><Icon name="search"/></button>
      <button className="tool" aria-label="操作与快捷键" title="操作与快捷键　F1" onClick={()=>open('help')}><Icon name="keyboard"/></button>
    </header>}
    <div className="stage" inert={!!busy || writer.exporting || hasDrafts}>
      {!project && <Library writer={writer} create={create} help={()=>open('help')} openCenter={openProjectCenter}/>}
      {project && (overview || !work) && <WorkCenter key={project.id+':'+(searchDestination?.kind==='work'?searchDestination.target.id:'')} project={project} initialRows={searchDestination?.rows} initialWorkId={searchDestination?.kind==='work'?searchDestination.target.id:undefined} onOpen={visit} onRelations={work?()=>void writer.enterStory('relations'):undefined}
        onCreate={create} onImport={()=>startImport()} onChanged={() => { browse(true); return writer.reloadProject() }} onBackup={()=>void writer.prepareBackups()}/>}
      {work && <div className="workspace-host" hidden={overview} inert={overview}>
        <EditorActivation.Provider value={activation.sequence}>
          <Writing chapterAction={chapterAction} visitChapter={visitChapter} moveChapter={moveChapter} writer={writer} prefs={prefs} set={set} create={create} focus={focus} blocked={modal||!!busy||find}
            history={{intent:historyIntent, handled:()=>requestHistory(undefined), reportVisible:showHistory}}
            onAnnotations={annotations.open} onLineJump={lineJump.open} reset={reset} find={find} search={findInText} onFocus={focusWriting} choose={visit}/>
        </EditorActivation.Provider>
      </div>}
    </div>
    {proof.dialog}
    {lineJump.dialog}
    {projectSearch&&project&&work&&<StudioSearchDialog mode={projectSearch.mode} projectId={project.id}
      documentId={work.documentId} workId={work.id} manuscripts={project.works} documents={project.manuscriptDocuments}
      resume={projectSearch.resume} onResumeChange={rememberSearch} onClose={closeProjectSearch} onNavigate={navigateSearch}/>}
    {planning && project && work && chapter && <StructureWorkspace project={project} work={work} currentId={chapter.id} initialNodeId={nodeTarget} initialLocation={nodeLocation} initialData={searchDestination?.structure}
      onOpenWriting={nodeWriting.open} onClose={closeStory} onOpenChapter={(documentId,id) => {
        void writer.selectLinkedChapter(project.id,work.id,documentId,id,closeStory)
      }}/>}
    {workspaceOpen && project && work && chapter && <WorkspacePanel key={project.id} projectId={project.id} writer={writer}
      target={{workId:work.id,documentId:work.documentId,chapterId:chapter.id}} light={prefs.light} onClose={()=>showWorkspace(false)}/>}
    {error && !modal && <div role="alert" className="notice error">
      <Icon name="warning"/><span>{error}</span><button aria-label="关闭错误提示" onClick={writer.clearError}><Icon name="close"/></button>
    </div>}
    <footer>
      {!focus&&<CommandBar active={activeCommands} settings={bindings.profile.settings} blocked={modal||!!busy||!ready}
        warning={bindings.profile.problem} customize={customize}/>}
      {focus && <button onClick={focusWriting} aria-label="退出专注模式"><Icon name="unfocus" size={14}/>退出专注</button>}
      {proof.canResume && !overview && <button disabled={modal || !!busy} title="保存当前输入并复查文稿" onClick={reviewManuscript}>
        <Icon name="checkCircle" size={14}/>继续校对</button>}
      {writer.adoptionStep && !overview && <button disabled={modal || !!busy} className="adoption-step"
        title={writer.adoptionLabel + (writer.adoptionStep === 'undo' ? '　Ctrl+Z' : '　Ctrl+Y') + '　继续编辑或切换章节前可用'}
        aria-keyshortcuts={writer.adoptionStep === 'undo' ? 'Control+Z' : 'Control+Y Control+Shift+Z'}
        onClick={() => stepAdoption(writer.adoptionStep === 'redo')}>
        <Icon name={writer.adoptionStep} size={14}/>{writer.adoptionLabel}</button>}
      {canRecheck && !overview && <div className="review-shortcut">
        <button disabled={modal || !!busy} title={hasReviewCopy ? '保存正文并与上次选稿时的副本重新对照'
          : recheck.mode === 'compare' ? '保存正文并沿用选章顺序，需重新选择对照稿'
          : '保存正文并沿用上次的文件名和选章顺序，需重新选择文件夹'}
          onClick={() => { setRecheck({ ...recheck, resume: true }); void writer.prepareExport(recheck.mode) }}>
          <Icon name={hasReviewCopy ? 'document' : 'search'} size={14}/>{recheck.mode === 'compare' ? '继续对照' : '继续核对 TXT'}
        </button>
        {hasReviewCopy && <button disabled={modal || !!busy} aria-label="结束对照" title="结束对照，清除选稿副本，保留正文修改"
          onClick={() => {
            setRecheck(undefined)
            writer.field.current?.focus({ preventScroll: true })
          }}><Icon name="close" size={14}/></button>}
      </div>}
      {busy || writer.message ? <span className="foot-message" role="status" title={busy||writer.message}>{busy || writer.message}</span> :
        work ? <div className="hints"><Icon name="mouse" size={14}/><kbd>Ctrl Shift N</kbd>新建章节<span>·</span><kbd>F2</kbd>重命名<span>·</span>右键 区域菜单</div> :
        <span className="hints"><Icon name="keyboard" size={14}/>Ctrl N　新建{project?'作品':'项目'}{!project&&'　　 Ctrl O　打开项目'}</span>}
      <span className="spacer"/>
      {work && saving.status!=='clean' && writer.checkpoint && ('length' in writer.checkpoint
        ? <span className="checkpoint-state" data-testid="checkpoint-ready" data-checkpoint-length={writer.checkpoint.length}
            title="已暂存恢复草稿，正文仍在等待保存">草稿已暂存</span>
        : <span className="checkpoint-state checkpoint-error" title={explain(writer.checkpoint.error)}>草稿暂存失败</span>)}
      {work && <button className={'save-state ' + saving.status} aria-label="立即保存" onClick={()=>void writer.saveNow()}
        disabled={!!busy} title="立即保存　Ctrl+S">
        <Icon name={saving.status==='error'?'warning':saving.status==='clean'?'checkCircle':'clock'} size={14}/>
        <span role="status">{saveLabels[saving.status]}</span>
        {saving.status==='clean' && <time>{stamp(work.updatedAt)}</time>}
      </button>}
      <span className="scope">Visual Story Studio</span>
    </footer>

    {!project && projectCenter && <ProjectCenter onInspect={inspectPreservation} onClose={closeProjectCenter}
      onOpen={writer.openRecent} opening={!!busy || !!writer.upgrade}
      failedUpgradeId={writer.failedUpgrade?.upgradeProjectId} openError={error}/>}
    {documentUtility && <DocumentUtilityDialog label={documentUtility.kind === 'extensions' ? '扩展' : '剧本格式交换'}
      dirty={utilityDirty} onClose={closeDocumentUtility}>
      <Suspense fallback={<p role="status" className="story-panel-message">正在打开文稿工具…</p>}>
        {documentUtility.kind === 'extensions'
          ? <Extensions projectId={project?.id} documentId={work?.documentId} chapterId={chapter?.id}
            documentRevision={work?.revision} onClose={closeDocumentUtility} onDirtyChange={setUtilityDirty} onLocate={locateExtensionReview}/>
          : project && work && <Interchange projectId={project.id} workId={work.id}
            onClose={closeDocumentUtility} onDirtyChange={setUtilityDirty}
            onImported={snapshot=>openImportedScript(snapshot,documentUtility.Editor)}/>}
      </Suspense>
    </DocumentUtilityDialog>}
    {writer.upgrade && <UpgradeDialog writer={writer} info={writer.upgrade}/>}
    {project&&work&&searchDestination?.kind==='story'&&<StoryWorkspace tool={searchDestination.tool!} project={project} work={work} initialLocation={searchDestination.location} initialCastWorkId={searchDestination.target.occurrence?searchDestination.target.context.workId??undefined:undefined} initialData={searchDestination.data} notice={error||writer.message} onClose={closeSearchStory} onNavigate={async(next,nodeId,location,confirm)=>{await writer.select(next.documentId,()=>{closeSearchStory();if(nodeId){setNodeLocation(location);targetNode(nodeId);showStory(true);writer.markPlanningDialog(true)}},confirm)}}/>}
    {project && work && writer.storyTool && <StoryWorkspace tool={writer.storyTool} project={project} work={work}
      onClose={writer.closeStory} notice={error||writer.message}
      onNavigate={async(next,nodeId,location,confirm)=>{await writer.select(next.documentId,()=>{
        writer.closeStory()
        browse(false)
        search(false)
        if (nodeId) {
          writer.markPlanningDialog(true)
          targetNode(nodeId)
          setNodeLocation(location)
          showStory(true)
        } else activateEditor()
      },confirm)}}/>}
    {project && writer.backups && <BackupDialog project={project} onClose={writer.closeBackups} closeNotice={writer.message}/>}
    {intake && project && project.id===intake.projectId && <ImportDialog writer={writer} project={project}
      initialName={intake.initialName} closeRequest={intake.closeRequest} onImported={finishImport}
      onClose={()=>{setIntake(undefined);writer.clearError()}}/>}
    {writer.exporting && project && work && chapter && (writer.comparing ? <FileCompareDialog
      project={project} work={work} currentId={chapter.id} closeNotice={writer.message}
      recheck={canRecheck && recheck.resume && recheck.mode === 'compare' ? recheck : undefined}
      onResume={() => setRecheck(undefined)}
      onClose={closeReview}
      onAdopt={(edit, plan, current) => writer.adoptExternal(work, edit, current,
        (updated, target) => revealReview(updated, target, { mode: 'compare', ...plan }))}
      onEdit={(target, plan, current) => editReview(target, { mode: 'compare', ...plan }, current)}/> :
      <ExportDialog projectId={project.id}
      work={work} currentId={chapter.id} closeNotice={writer.message}
      recheck={canRecheck && recheck.resume && recheck.mode === 'export' ? recheck.settings : undefined}
      onClose={closeReview}
      onEdit={(target, settings, current) => editReview(target, { mode: 'export', settings }, current)}/>)}
    {bindings.customizing&&<CommandSettings onClose={finishCustomizing} profile={bindings.profile} install={bindings.install}/>}
    {promptTasks.dialog}
    {annotations.dialog}
    {writingStats.dialog}
    {workSearch && work && <WorkSearchDialog work={work} onClose={closeWorkSearch}
      onLocate={locateWorkHit} onReplace={writer.replaceChapters}/>}
    {hasDrafts && project && <PendingDrafts key={project.id} project={project} writer={writer} onClose={leaveProject}/>}
    {structure && work && <Dialog title={(structure.redo?'重做':'撤销')+structure.name} busy={!!busy}
      error={error} close={dismissStructure}>
      <p>将在《{work.title}》中{structure.redo?'重做':'撤销'}上次的「{structure.name}」。</p>
      <p className="form-hint">将保留原有历史和正文块。撤销新建或拆分时，新增章会移入回收站。确认前不会写入。</p>
      <div className="actions">
        <button data-initial disabled={!!busy} onClick={dismissStructure}>取消</button>
        <button data-testid="structure-confirm" className="primary" disabled={!!busy} onClick={()=>{
          void writer.undoStructure(structure).then(()=>{dismissStructure();enterChapter()},reason=>writer.fail(explain(reason)))
        }}>确认{structure.redo?'重做':'撤销'}</button>
      </div>
    </Dialog>}

    {/* Keep any form beneath the close prompt mounted, including its retry key. */}
    {popup && <Dialog key={popup} title={titles[popup]} close={dismiss} error={blockedExit?'':error} busy={!!busy || !!blockedExit}>
      {popup==='project' && <NewProject writer={writer} cancel={dismiss} created={()=>show('work')}/>}
      {popup==='work' && <NewWork writer={writer} cancel={dismiss} onImport={startImport} created={()=>{dismiss();search(false);activateEditor()}}/>}
      {popup==='commands' && <CommandList commands={present(commandList)} close={dismiss}/>}
      {popup==='help' && <Help/>}
      {popup==='reset' && <>
        <p>恢复默认三区布局、字号和配色。作品和正文会保留。</p>
        <div className="actions"><button data-initial onClick={dismiss}>取消</button>
          <button className="primary" onClick={()=>{
            set(defaultPreferences);resetKey(n=>n+1);dismiss();activateEditor()
          }}>恢复布局</button>
        </div>
      </>}
      {busy && <p className="dialog-message" role="status">{busy}…</p>}
    </Dialog>}
    {chapterForm && work && <ChapterDialog {...chapterForm} work={work} busy={!!busy || !!blockedExit}
      error={blockedExit?'':error} close={dismissChapter} onEdit={()=>{writer.markChapterName(true);writer.clearError()}} submit={action=>{
        if ('title' in action) writer.markChapterName(true)
        void writer.editChapter(chapterForm.id,action,()=>{ writer.markChapterName(false);setForm(undefined); enterChapter() })
      }}/>}
    {blockedExit && <Dialog key={confirmLoss?'discard':'unsaved'} title={confirmLoss?'放弃未保存的修改？':'正文还没有保存'} busy={!!busy} error={error} close={writer.cancelExit}>
      {confirmLoss ? <p>将放弃窗口中尚未保存的输入，请先确认需要的内容已另存。若磁盘仍然不可写，已有的暂存草稿可能会在重开时再次提示。</p> :
        <p>{explain(saving.error)} 窗口将保留当前正文。</p>}
      {writer.message && <p role="status" className="dialog-message">{writer.message}</p>}
      <div className="actions" inert={!!busy} onKeyDown={e=>{
        if (e.repeat && (e.key==='Enter' || e.code==='Space')) e.preventDefault()
      }}>
        {confirmLoss ? <>
          <button className="danger discard-confirm" onClick={()=>void writer.leave(blockedExit,true)}>确认放弃并关闭</button>
          <button onClick={()=>void writer.exportDraft()}>另存副本</button>
          <button className="primary" data-initial onClick={writer.cancelExit}>继续编辑</button>
        </> : <>
          <button data-initial onClick={writer.cancelExit}>继续编辑</button>
          <button onClick={()=>void writer.exportDraft()}>另存副本</button>
          <button className="primary" onClick={()=>void writer.leave(blockedExit)}>重试并关闭</button>
          <button className="danger" onClick={()=>askDiscard(true)}>放弃修改…</button>
        </>}
      </div>
    </Dialog>}
  </div>
}

createRoot(document.getElementById('root')!).render(isAuxiliaryWindow()?<AuxiliaryWindow/>:<Studio/>)
