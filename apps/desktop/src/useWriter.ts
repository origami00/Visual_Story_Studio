import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Autosave, type SaveState, type RecoveryState } from './autosave'
import { historyApi, type HistoryEntry, type StructuralChange } from './historyApi'
import { DraftRecovery, UnconfirmedDraft, type RecoveryAction } from './draftRecovery'
import { cleanExportSource, navigateExport, type ExportSource } from './exportNavigation'
import { prepareAdoption, reverseAdoption, type AdoptionEdit, type AdoptionResult, type AdoptionStep } from './adoptionEdit'
import type { ReaderLocation } from './readerEdit'
import { editorText, type EditorRange } from './lineEndings'
import { ManuscriptEdits } from './manuscriptEdits'
import { captureViewport, restoreViewport } from './Manuscript'
import { lastWritingPosition, rememberWritingPosition, setWritingPositionEnabled, writingPositionEnabled } from './writingPosition'
import { explain, native, type UpgradeInfo, type Project, type ProjectSummary, type Work, type ChapterAction } from './native'

import type { WorkSearchSnapshot, WorkReplacementTarget } from './workSearch'
import { creativeNative, type ResolveCreative } from './creativeRecovery'
import { lastChapter, lastWork, rememberChapter } from './readingPosition'
import type { StoryTool } from './StoryWorkspace'
import { recordProjectOpened } from './projectCenter/catalog'
import { isUpgradeId, matchesUpgradePlan, matchesUpgradeReceipt, parseUpgradeRequirement } from './upgradeGuard'

type Session = {
  project: Project
  work: Work | null
  chapterId: string
  view: number
  saver: Autosave | null
  opening: boolean
  recovery?: DraftRecovery
  edits?: ManuscriptEdits
  adoption?: AdoptionStep
}
type ExportSession = ExportSource & { session: Session; origin: HTMLElement | null; mode: 'export' | 'compare' }
function active(s: Session) {
  return s.work?.chapters.find(c => c.id === s.chapterId && !c.archived)
}

type WriterUpdates = {
  session: { readonly current: Session | null }
  setWork: (work: Work) => void
  setProject: (project: Project) => void
  setSaving: (state: SaveState) => void
  reportCheckpoint: (state: RecoveryState) => void
  refreshHistory: (increment: (value: number) => number) => void
}

function updateWork(updates: WriterUpdates, current: Session, updated: Work) {
  current.work = updated
  current.project = { ...current.project, works: current.project.works.map(w => w.documentId === updated.documentId ? updated : w) }
  updates.setWork(updated)
  updates.setProject(current.project)
}

// A fresh saver may be created while the comparison still owns the previous
// session. Keep its callbacks outside the render scope so they cannot retain
// that dialog, its manuscript and the chain of earlier savers through it.
function chapterSaver(updates: WriterUpdates, current: Session, documentId: string, initial: string, revision: number) {
  const projectId = current.project.id
  const chapterId = current.chapterId
  const write = (text: string, expected: number, commandId: string) =>
    native.save(projectId, documentId, chapterId, text, expected, commandId)
  const checkReceipt = (text: string, expected: number, commandId: string, previous: string) =>
    native.checkReceipt(projectId, documentId, chapterId, text, expected, commandId, previous)
  return new Autosave(initial, revision, write, state => {
    if (updates.session.current !== current || !current.work) return
    updates.setSaving(state)
    if (state.revision !== current.work.revision) {
      const now = Date.now()
      updates.refreshHistory(n => n + 1)
      updateWork(updates, current, { ...current.work, revision: state.revision, updatedAt: now,
        chapters: current.work.chapters.map(c => c.id === chapterId ? { ...c, updatedAt: now } : c) })
    }
  }, checkReceipt, 650, {
    write: (text, expectedRevision, commandId) => historyApi.stage({
      projectId, documentId, chapterId, expectedRevision, commandId,
    }, text),
    notify: state => { if (updates.session.current === current) updates.reportCheckpoint(state) },
  })
}

type Leave = 'quit' | 'library'
type UpgradeFailure = { upgradeProjectId: string; message: string }
const fresh: SaveState = { status: 'clean', revision: 0 }
const finishComposition = '请先完成输入法组词，再保存或切换。'
const upgradeMismatch = '升级信息与选中的项目或版本不符。请刷新项目列表，重新诊断后再打开。'
const chapterPending = '章名尚未提交。请先完成操作，或取消本次修改后再关闭窗口。'

// Serialise all transitions that can retire an editor. No change in visibility
// or native binding is allowed to race a pending save or an unfinished IME input.
export function useWriter() {
  const [ready, setReady] = useState(false)
  const [library, setLibrary] = useState<ProjectSummary[]>([])
  const [project, setProject] = useState<Project | null>(null)
  const [work, setWork] = useState<Work | null>(null)
  const [selectedId, setSelectedId] = useState('')
  const [view, setView] = useState(0)
  const [resumeEnabled, setResumeEnabled] = useState(true)
  const chapter = work?.chapters.find(c => c.id === selectedId && !c.archived)
  const retry = useRef<{ fingerprint:string; key:string } | null>(null)
  const [saving, setSaving] = useState<SaveState>(fresh)
  const [checkpoint, reportCheckpoint] = useState<RecoveryState>(null)
  const [historyRefresh, refreshHistory] = useState(0)
  const [reversible, setReversible] = useState<{ view:number; revision:number; action:StructuralChange }>()
  const pendingHistory = useRef(false)
  const [upgrade, offerUpgrade] = useState<UpgradeInfo>()
  const [backups, showBackups] = useState(false)
  const managing = useRef(false)
  const [storyTool, setStoryTool] = useState<StoryTool>()
  const inStory = useRef(false)
  const [exportDialog, showExport] = useState<ExportSession | null>(null)
  const exportOpen = useRef<ExportSession | null>(null)
  const [busy, setBusy] = useState('')
  const [problem, setError] = useState<string | SaveState | UpgradeFailure>('')
  const [message, setMessage] = useState('')
  const [blockedExit, setBlockedExit] = useState<Leave | null>(null)
  // A save notice belongs to one failed attempt. A retry, even an automatic
  // one, replaces its state without hiding unrelated project or export errors.
  const failedUpgrade = typeof problem !== 'string' && 'upgradeProjectId' in problem ? problem : undefined
  const error = typeof problem === 'string' ? problem : failedUpgrade ? failedUpgrade.message :
    problem === saving && saving.status === 'error' && !blockedExit
      ? `${explain(saving.error)} 当前正文仍保留在窗口中，可重试或另存副本。`
      : ''
  const session = useRef<Session | null>(null)
  const updates = { session, setWork, setProject, setSaving, reportCheckpoint, refreshHistory }
  const field = useRef<HTMLTextAreaElement>(null)
  const composing = useRef(false)
  const transition = useRef(false)
  const queuedExit = useRef(false)
  const pendingChapterName = useRef(false)
  const pendingPlanning = useRef(false)
  const quitConfirmed = useRef(false)
  const close = useRef<() => void>(() => {})
  const externalClose = useRef<(() => void) | null>(null)

  // The first paint can precede the completion of recordProjectOpened.
  // Wait for the unlocked editor and consume the preference exactly once.
  useLayoutEffect(() => {
    const current = session.current
    if (busy || !current?.opening || current.view !== view) return
    current.opening = false
    const item = active(current)
    const area = field.current
    if (!current.work || !item || current.project.drafts?.length || current.project.creativeDrafts?.length ||
        !area || area.readOnly || !area.clientWidth || area.dataset.document !== item.id ||
        area.dataset.view !== String(view) || area.value !== editorText(item.text) ||
        composing.current || document.querySelector('dialog[open]')) return
    if (document.activeElement === document.body) area.focus({ preventScroll: true })
    const last = lastWritingPosition(current.project.id, current.work, item)
    if (last) restoreViewport(area, last.view, last.height)
  }, [busy, project?.id, view])

  function rememberPosition() {
    const current = session.current
    const area = field.current
    if (!resumeEnabled || !current?.work || !area || composing.current || !area.clientWidth ||
        current.project.drafts?.length || current.project.creativeDrafts?.length ||
        current.saver?.state.status !== 'clean' || current.saver.state.revision !== current.work.revision) return
    const item = active(current)
    if (!item || area.dataset.document !== item.id || area.dataset.view !== String(current.view) ||
        area.value !== editorText(item.text)) return
    rememberWritingPosition(current.project.id, current.work, item, captureViewport(area), area.clientHeight)
  }

  function setResume(enabled: boolean) {
    if (!session.current || transition.current) return
    if (setWritingPositionEnabled(session.current.project.id, enabled)) setResumeEnabled(enabled)
    else setError('无法更改本机的停笔位置偏好。请检查本机存储空间。')
  }

  // Read the candidate once per editor binding. A later text commit retires
  // it; no history scan needs to run on each keystroke or idle save.
  useEffect(() => {
    const current = session.current
    if (!current?.work) return
    const {documentId, revision} = current.work
    let alive = true
    historyApi.candidate(current.project.id, documentId).then(action => {
      if (alive && session.current === current) setReversible(action ? {view, revision, action} : undefined)
    }, reason => {
      if (alive && session.current === current) {
        setReversible(undefined)
        setError('暂时不能撤销章节操作。' + explain(reason))
      }
    })
    return () => { alive = false }
  }, [view, project?.id, work?.documentId])

  useEffect(() => {
    let remove: (() => void) | undefined
    let alive = true
    async function start() {
      const cleanup = await native.protectWindow(() => close.current())
      if (!alive) { cleanup(); return }
      remove = cleanup
      setReady(true)
      await refreshLibrary()
    }
    void start().catch(reason => setError(explain(reason)))
    return () => { alive = false; remove?.(); session.current?.saver?.dispose() }
  }, [])

  useEffect(() => {
    if (!message) return
    const timeout = setTimeout(() => setMessage(''), 4200)
    return () => clearTimeout(timeout)
  }, [message])

  async function refreshLibrary() {
    try { setLibrary(await native.list()) }
    catch (reason) { setError(explain(reason)) }
  }

  function choose(next: Project, selected: Work | null, preferred?: string) {
    const item = selected && (selected.chapters.find(c => c.id === preferred && !c.archived) ?? lastChapter(next.id, selected))
    const view = (session.current?.view ?? 0) + 1
    session.current?.saver?.dispose()
    reportCheckpoint(null)
    setReversible(undefined)
    refreshHistory(n => n + 1)
    composing.current = false
    const opening = !session.current
    if (opening) setResumeEnabled(writingPositionEnabled(next.id))
    const current: Session = { project: next, work: selected, chapterId: item?.id ?? '', view, saver: null, opening }
    setView(view)
    setSelectedId(current.chapterId)
    session.current = current
    setProject(next)
    setWork(selected)
    setSaving(selected ? { status: 'clean', revision: selected.revision } : fresh)
    if (!selected || !item) return
    rememberChapter(next.id, selected.documentId, item.id)
    current.saver = chapterSaver(updates, current, selected.documentId, item.text, selected.revision)
  }
  function change(value: string, range?: EditorRange, kind?: string) {
    const current = session.current
    if (!current?.work) return
    const item = active(current)
    if (!item || item.text === value) return
    const text = (current.edits ??= new ManuscriptEdits()).apply(item.text, value, range, kind)
    if (item.text === text) return
    current.adoption = undefined
    updateWork(updates, current, { ...current.work, chapters:current.work.chapters.map(c=>c.id===item.id ? {...c,text} : c) })
    setMessage('')
    current.saver?.change(text)
  }
  function composition(active: boolean) {
    composing.current = active
    if (!active) {
      if (field.current) change(field.current.value)
      setError(previous => previous === finishComposition ? '' : previous)
    }
    session.current?.saver?.setComposing(active)
  }
  async function flush(reportFailure = false, leaving = false) {
    if (composing.current) {
      setError(finishComposition)
      return false
    }
    // A queued native close can run between a chapter mutation and React's next commit.
    // Never flush an old DOM value over a newly merged manuscript with the same item ID.
    if (session.current && field.current && field.current.dataset.document === session.current.chapterId &&
        field.current.dataset.view === String(session.current.view)) change(field.current.value)
    const saver = session.current?.saver
    if (!saver) return true
    const saved = await (leaving ? saver.flushForExit() : saver.flush())
    if (!saved && saver === session.current?.saver) {
      if (saver.state.status !== 'error') setError('当前输入尚未确认，请完成输入后重试。')
      // The overview and the new-work dialog hide the editor's own save alert.
      else if (reportFailure || !field.current) setError(saver.state)
    }
    return saved
  }
  async function run(label:string, action:()=>Promise<boolean>, after?:()=>void) {
    if (transition.current) return false
    if (composing.current) {
      setError(finishComposition)
      return false
    }
    const fromExport = !!exportOpen.current
    transition.current = true
    setBusy(label)
    setError('')
    setMessage('')
    if (field.current) field.current.readOnly = true
    let ok = false
    try {
      ok = await action()
      if (ok) after?.()
      return ok
    } catch (reason) {
      setError(explain(reason))
      return false
    } finally {
      // Keep the editor locked until the OS destroys the confirmed window.
      // Repeated close requests during that last flush are already satisfied.
      if (!quitConfirmed.current) {
        transition.current = false
        setBusy('')
        if (field.current) field.current.readOnly = false
        if (queuedExit.current) {
          // An in-dialog action can dismiss export itself. A close requested
          // while it was still open must never become permission to quit.
          if (ok && !fromExport) queueMicrotask(() => close.current())
          else setMessage('操作尚未完成，窗口已保留。')
        }
      }
      queuedExit.current = false
    }
  }
  async function rememberOpened(id: string) {
    try { await recordProjectOpened(id) }
    catch (reason) { setError(explain(reason)) }
  }
  function openRecent(selected: ProjectSummary) {
    return open(() => native.recent(selected.id), undefined, selected)
  }
  function open(action:()=>Promise<Project | null>, after?:()=>void, selected?: ProjectSummary) {
    return run('正在打开项目', async () => {
      let next:Project|null
      try { next = await action() }
      catch (error) {
        const required = parseUpgradeRequirement(error)
        if (!required) throw error
        // A stale list must not request a plan for a different registration.
        if (selected && required.projectId !== selected.id) throw new Error(upgradeMismatch)
        const info = await native.upgradeInfo(required.projectId)
        const token = info?.token
        if (!matchesUpgradePlan(required, info, selected)) {
          if (isUpgradeId(token)) await native.cancelUpgrade(token).catch(() => {})
          throw new Error(upgradeMismatch)
        }
        offerUpgrade(info)
        return false
      }
      if (!next) return false
      const draft = next.drafts?.[0]
      choose(next, next.works.find(w => w.documentId === draft?.documentId) ?? lastWork(next), draft?.chapterId)
      await rememberOpened(next.id)
      return true
    }, after)
  }
  function dismissUpgrade() {
    const request = upgrade
    if (!request || transition.current) return
    // Do not allow another project to open until the native owner has
    // finished releasing this plan. A late error belongs to this selection.
    void run('正在取消升级', async () => {
      try {
        await native.cancelUpgrade(request.token)
        return true
      } finally {
        offerUpgrade(undefined)
      }
    })
  }
  function applyUpgrade() {
    const request = upgrade
    if (!request) return
    return run('正在备份、升级并校验项目', async () => {
      try {
        const result = await native.upgrade(request.token)
        if (!matchesUpgradeReceipt(request, result)) throw new Error(
          '无法核对升级回执，升级可能已提交。请保留项目目录和迁移备份，退出应用后重新启动并诊断项目。')
        const next = result.project
        const draft = next.drafts?.[0]
        choose(next, next.works.find(w => w.documentId === draft?.documentId) ?? lastWork(next), draft?.chapterId)
        setMessage('项目已升级。原数据库备份位于 ' + result.backupPath)
        await rememberOpened(next.id)
        return true
      } catch (reason) {
        // Only an applied plan can report migration and backup information.
        // A later preflight or cancellation error must not replace that record.
        setError({ upgradeProjectId: request.projectId, message: explain(reason) })
        return false
      } finally {
        offerUpgrade(undefined)
      }
    })
  }
  function enterStory(tool:StoryTool) {
    if (!session.current?.work || inStory.current) return
    return enterOverview(() => {
      // A queued native close may precede React's first commit of the dialog.
      inStory.current = true
      setStoryTool(tool)
    })
  }
  function closeStory() {
    inStory.current = false
    setStoryTool(undefined)
    setMessage('')
  }
  function enterOverview(after:()=>void) {
    return run('正在确认项目已保存', async () => !!session.current && await flush(true), () => {
      rememberPosition()
      after()
    })
  }
  function prepareBackups() {
    return enterOverview(() => { managing.current = true; showBackups(true) })
  }
  function closeBackups() {
    managing.current = false
    showBackups(false)
    setMessage('')
  }
  // Search can land in the same editor. Remounting its textarea would discard
  // the author's native undo stack even though only the selection changed.
  function retainEditor(current: Session, next: Project, work: Work, chapterId: string) {
    const previous = current.work
    if (!previous || current.project.id !== next.id || previous.id !== work.id ||
        previous.documentId !== work.documentId || previous.revision !== work.revision ||
        current.chapterId !== chapterId) return false
    const visible = work.chapters.find(c => c.id === chapterId && !c.archived)
    if (!visible || active(current)?.text !== visible.text) return false
    current.project = next
    current.work = work
    setProject(next)
    setWork(work)
    return true
  }
  async function reloadProject() {
    const current = session.current
    if (!current || current.saver && current.saver.state.status !== 'clean')
      throw new Error('请先保存当前正文。')
    const updated = await native.refreshProject(current.project.id)
    if (session.current !== current || current.saver && current.saver.state.status !== 'clean')
      throw new Error('当前项目已变化，请重新打开核对。')
    const selected = updated.works.find(w => w.documentId === current.work?.documentId)
    const next = selected ?? lastWork(updated)
    if (!selected || !retainEditor(current, updated, selected, current.chapterId)) choose(updated, next)
  }
  function createWork(name:string, command:string, after:()=>void) {
    return run('正在创建作品', async () => {
      const current = session.current
      if (!current || !await flush(true)) return false
      const created = await native.newWork(current.project.id, name, command)
      choose({ ...current.project, works: [created, ...current.project.works.filter(w => w.id !== created.id)] }, created)
      return true
    }, after)
  }
  function select(documentId:string, after:()=>void, confirm?:()=>Promise<boolean>) {
    return run('正在切换作品', async () => {
      const current = session.current
      if (!current || !await flush()) return false
      if (confirm && !await confirm()) return false
      if (session.current !== current || composing.current || current.saver && current.saver.state.status!=='clean') return false
      const next = current.project.works.find(w => w.documentId === documentId)
      if (!next) throw new Error('作品已不可用。')
      if (current.work?.documentId !== next.documentId) choose(current.project, next)
      return true
    }, after)
  }
  function openAuxiliary(action:()=>Promise<void>) {
    return run('正在保存并打开辅助窗口', async () => {
      if (!session.current || !await flush(true)) return false
      await action()
      return true
    })
  }
  function selectWorkspaceTarget(projectId:string, workId:string, documentId:string, chapterId:string,
    validate:()=>Promise<boolean>, after:()=>void) {
    return run('正在定位辅助窗口中的章节', async () => {
      const current = session.current
      if (current?.project.id !== projectId || !await flush(true)) return false
      const next = current.project.works.find(item=>item.id===workId && item.documentId===documentId)
      if (!next?.chapters.some(item=>item.id===chapterId && !item.archived))
        throw new Error('辅助窗口中的章节已不可用。')
      if (!await validate()) return false
      if (current.work?.documentId!==documentId || current.chapterId!==chapterId) choose(current.project,next,chapterId)
      return true
    }, after)
  }
  // Search and import use a fresh project and an exact DocumentItem identity.
  // The resolver runs only after the existing save/IME boundary has passed.
  function navigateDocument(load:()=>Promise<{project:Project;documentId:string;chapterId?:string}>,after:()=>void,importProjectId?:string){
    return run(importProjectId ? '正在导入并核对文稿' : '正在核对并定位搜索目标',async()=>{
      const current=session.current
      if(!current||!await flush(true))return false
      if(importProjectId && current.project.id!==importProjectId)throw new Error('当前项目已切换，请保留原稿。')
      const plan=await load()
      if(session.current!==current||plan.project.id!==current.project.id)throw new Error(importProjectId ? '项目已切换，请核对导入结果。' : '项目已切换，请重新搜索。')
      if(composing.current||current.saver&&current.saver.state.status!=='clean')throw new Error('当前输入尚未确认保存，请完成输入后重试。')
      const next=plan.project.works.find(item=>item.documentId===plan.documentId)
      if(!next||plan.chapterId&&!next.chapters.some(c=>c.id===plan.chapterId&&!c.archived))throw new Error(importProjectId ? '找不到导入的章节，请核对导入结果。' : '搜索目标已隐藏或归档。')
      const chapterId = plan.chapterId ?? lastChapter(plan.project.id, next).id
      if (!retainEditor(current, plan.project, next, chapterId)) choose(plan.project, next, chapterId)
      return true
    },after)
  }
  function openPlanning(after:()=>void) {
    return run('正在保存正文并打开故事规划', async () => {
      if (!session.current?.work || !await flush(true)) return false
      return true
    }, after)
  }
  function selectChapter(id:string, after:()=>void) {
    return run('正在切换章节', async () => {
      const current = session.current
      if (!current?.work || !await flush()) return false
      if (!current.work.chapters.some(c=>c.id===id && !c.archived)) throw new Error('该章节不可用。')
      if (current.chapterId !== id) choose(current.project, current.work, id)
      return true
    }, after)
  }
  function selectLinkedChapter(projectId:string,workId:string,documentId:string,chapterId:string,after:()=>void) {
    return run('正在打开关联章节',async()=>{
      const current=session.current
      if (current?.project.id!==projectId || current.work?.id!==workId || !await flush(true)) return false
      const next=current.project.works.find(doc=>doc.id===workId && doc.documentId===documentId)
      if (!next?.chapters.some(chapter=>chapter.id===chapterId && !chapter.archived))
        throw new Error('关联的小说文稿或章节已不可用。')
      if (current.work.documentId!==documentId || current.chapterId!==chapterId) choose(current.project,next,chapterId)
      return true
    },after)
  }
  function editChapter(id:string, action:ChapterAction, after:()=>void) {
    return run('正在保存章节', async () => {
      const current = session.current
      if (!current?.work || !await flush(true)) return false
      const previous = current.work
      const fingerprint = JSON.stringify([current.project.id,previous.documentId,previous.revision,id,action])
      if (retry.current?.fingerprint !== fingerprint) retry.current = {fingerprint,key:crypto.randomUUID()}
      const result = await native.editChapters(current.project.id,previous.documentId,previous.revision,id,action,retry.current.key)
      if (result.work.documentId !== previous.documentId || result.work.id !== previous.id ||
          result.work.revision !== previous.revision + 1 || !result.work.chapters.some(c=>c.id===result.selectedId && !c.archived)) {
        throw new Error('未能确认章节修改。请保留当前输入，重新打开项目核实。')
      }
      const keep = ['move','rename','archive'].includes(action.kind) && id !== current.chapterId
      const updated = { ...current.project, works:current.project.works.map(w=>w.documentId===previous.documentId?result.work:w) }
      choose(updated, result.work, keep ? current.chapterId : result.selectedId)
      retry.current = null
      if (action.kind==='archive') setMessage('章节已移入回收站，可从章节目录恢复。')
      if (action.kind==='restore') setMessage('已恢复章节和正文。')
      if (action.kind==='merge') setMessage('已合并到上一章，原章保留在回收站。')
      return true
    }, after)
  }

  function keyFor(parts: unknown[]) {
    const fingerprint = JSON.stringify(parts)
    if (retry.current?.fingerprint !== fingerprint) retry.current = {fingerprint, key: crypto.randomUUID()}
    return retry.current.key
  }

  // Keep the modal (and its retry key) intact on failure. The input is locked
  // before flushing, so confirmation cannot apply to a newly selected chapter.
  async function mutateHistory(label: string, action: (current:Session, previous:Work) => Promise<void>) {
    let failure: unknown
    const current = session.current
    const ok = await run(label, async () => {
      if (!current?.work || session.current !== current) return false
      try {
        if (!await flush(true)) throw new Error(explain(current.saver?.state.error))
        if (session.current !== current) throw new Error('当前章节已变化，请重新核对。')
        await action(current, current.work)
        retry.current = null
        return true
      } catch (error) {
        failure = error
        return false
      }
    })
    if (!ok) throw new Error(failure ? explain(failure) : '当前编辑尚未完成，请稍后重试。')
  }

  function installResult(current:Session, previous:Work, updated:Work, selectedId:string, delta:number) {
    if (current !== session.current || updated.id !== previous.id || updated.documentId !== previous.documentId ||
        updated.revision !== previous.revision + delta || !updated.chapters.some(c => c.id === selectedId && !c.archived))
      throw new Error('正文版本已变化。请保留输入并重开项目核实结果。')
    choose({ ...current.project, works:current.project.works.map(w=>w.documentId===previous.documentId?updated:w) }, updated, selectedId)
  }

  function replaceChapters(snapshot: WorkSearchSnapshot, replacement: string, confirmed: WorkReplacementTarget[]) {
    return mutateHistory('正在保留原稿并批量替换', async (s, previous) => {
      const { isWorkSearchCurrent, matchesReplacementReceipt } = await import('./workSearch')
      if (!isWorkSearchCurrent(previous, snapshot)) throw new Error('正文或章节已变化，请重新查找并预览。')
      const chapters = new Map(snapshot.chapters.map(chapter => [chapter.id, chapter]))
      const targets = await Promise.all(confirmed.map(async target => {
        const chapter = chapters.get(target.chapterId)
        if (!chapter) throw new Error('替换章节已变化，请重新查找。')
        const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(chapter.text))
        const sha256 = Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, '0')).join('')
        return {...target, sha256}
      }))
      const commandId = keyFor(['replace', s.project.id, previous.documentId, snapshot.revision, snapshot.query, replacement, targets])
      const updated = await native.replaceChapters(s.project.id, {
        workId: snapshot.workId, documentId: snapshot.documentId, expectedRevision: snapshot.revision,
        commandId, query: snapshot.query, replacement, targets,
      })
      if (!matchesReplacementReceipt(previous, updated, snapshot, replacement, confirmed))
        throw new Error('批量替换回执与预览不符。请按原选择重试，或重开项目核对正文和版本记录。')
      installResult(s, previous, updated, s.chapterId, targets.length)
      setMessage('批量替换已保存，可在版本历史恢复各章原稿。')
    })
  }

  function nameVersion(name: string, note: string) {
    return mutateHistory('正在创建命名版本', async (s, previous) => {
      const commandId = keyFor(['name', s.project.id, previous.documentId, s.chapterId, previous.revision, name, note])
      await historyApi.name({projectId:s.project.id,documentId:previous.documentId,chapterId:s.chapterId,
        expectedRevision:previous.revision,commandId},name,note)
      refreshHistory(n => n + 1)
      setMessage('已保存命名版本「' + name + '」。')
    })
  }
  function restoreVersion(entry: HistoryEntry, preview: string) {
    return mutateHistory('正在保留当前稿并恢复正文', async (s, previous) => {
      const commandId = keyFor(['restore',s.project.id,previous.documentId,s.chapterId,previous.revision,entry.id])
      const updated = await historyApi.restore({projectId:s.project.id,documentId:previous.documentId,
        chapterId:s.chapterId,expectedRevision:previous.revision,commandId},entry.id,preview)
      if (updated.chapters.find(c=>c.id===s.chapterId)?.text !== preview)
        throw new Error('恢复结果与预览不符，请重开项目核对。')
      installResult(s, previous, updated, s.chapterId, 1)
      setMessage('已恢复本章正文。新稿保存在「恢复前的正文」中。')
    })
  }
  function starVersion(entry:HistoryEntry) {
    return mutateHistory('正在更新星标', async (s, previous) => {
      const known=entry.markNo ?? 0
      const commandId=keyFor(['star',s.project.id,previous.documentId,s.chapterId,previous.revision,entry.id,known])
      await historyApi.star({projectId:s.project.id,documentId:previous.documentId,chapterId:s.chapterId,
        expectedRevision:previous.revision,commandId},entry.id,known)
      refreshHistory(n=>n+1)
      setMessage((known%2===0?'已标星':'已取消星标')+'「'+entry.name+'」。')
    })
  }
  function undoStructure(change: StructuralChange) {
    return mutateHistory('正在更新章节', async (s, previous) => {
      const commandId = keyFor(['undo',s.project.id,previous.documentId,previous.revision,change.operationId])
      const result = await historyApi.undo(s.project.id,previous.documentId,previous.revision,change.operationId,commandId)
      installResult(s,previous,result.work,result.selectedId,1)
      setMessage((change.redo ? '已重做' : '已撤销') + change.name + '。')
    })
  }
  async function resolveDraft(key: string, action: RecoveryAction) {
    const current = session.current
    let message = ''
    try {
      await mutateHistory(action === 'backup' ? '正在备份草稿' : '正在处理未保存草稿', async s => {
        const recovery = s.recovery ??= new DraftRecovery({
          export: native.export, resolve: historyApi.resolve, refresh: native.refreshProject,
        })
        const result = await recovery.perform(s.project, key, action)
        if (s !== session.current) throw new Error('项目已变化，请重新打开项目核对草稿。')
        message = result.message
        if (!result.project) return
        const next = result.project
        const pending = next.drafts[0]
        const selected = next.works.find(w => w.documentId === (pending?.documentId ?? result.documentId))
        if (!selected) throw new Error('未找到对应的文稿，请重新打开项目核对。')
        choose(next, selected, pending?.chapterId ?? result.chapterId)
        setMessage(message)
      })
    } catch (cause) {
      if (current?.recovery?.unconfirmed) throw new UnconfirmedDraft(explain(cause))
      throw cause
    }
    return message
  }
  function resolveCreative(request:ResolveCreative){
    return run('正在处理恢复草稿',async()=>{
      const current=session.current
      if(!current||request.projectId!==current.project.id||!await flush(true))return false
      const next=await creativeNative.resolve(request)
      if(next.id!==current.project.id)throw Error('COMMAND_PERMISSION_DENIED')
      choose(next,next.works.find(w=>w.documentId===current.work?.documentId)??lastWork(next),current.chapterId)
      return true
    })
  }
  async function saveNow() {
    if (transition.current) return false
    // Manual saves share the autosave queue. Never steal focus or swallow
    // keystrokes while a slow disk is committing the preceding change.
    const origin = session.current
    setError('')
    const saved = await flush()
    if (saved && origin && origin === session.current && !transition.current && origin.saver?.state.status === 'clean') {
      rememberPosition()
      setMessage('正文已保存到项目目录。')
      setBlockedExit(null)
    }
    return saved
  }
  function prepareExport(mode: ExportSession['mode'] = 'export'): Promise<boolean> {
    const origin = document.activeElement instanceof HTMLElement ? document.activeElement : null
    return run('正在确认正文已保存', async () => {
      const current = session.current
      if (!current?.work || !active(current) || exportOpen.current) return false
      if (!await flush(true) || current !== session.current || composing.current) return false
      if (current.saver?.state.status !== 'clean' || current.work.revision !== current.saver.state.revision)
        throw new Error(mode === 'compare' ? '正文尚未保存，请保存成功后再对照。' : '正文尚未保存，请保存成功后再导出。')
      const dialog = { mode, origin, session: current, project: current.project, work: current.work,
        chapterId: current.chapterId, view: current.view }
      exportOpen.current = dialog
      showExport(dialog)
      return true
    })
  }
  function closeExport(restoreFocus: boolean) {
    if (!exportDialog || exportOpen.current !== exportDialog) return
    exportOpen.current = null
    showExport(null)
    setMessage('')
    if (!restoreFocus) return
    const previous = exportDialog.origin
    requestAnimationFrame(() => {
      if (transition.current || exportOpen.current || document.querySelector('dialog[open]')) return
      const target = previous?.isConnected && previous !== document.body ? previous : field.current
      target?.focus({preventScroll:true})
    })
  }
  function finishExport() { closeExport(true) }
  async function verifiedTarget(selected: Work, target: ReaderLocation, current: () => boolean,
    activate: (dialog: ExportSession, chapterId: string) => void): Promise<boolean> {
    const dialog = exportDialog
    if (!dialog || exportOpen.current !== dialog || selected !== dialog.work || blockedExit ||
        composing.current || transition.current || quitConfirmed.current) return false
    const source = dialog.session
    const valid = () => exportOpen.current === dialog && session.current === source &&
      source.project === dialog.project && source.work === selected && source.chapterId === dialog.chapterId &&
      source.view === dialog.view && !source.recovery?.unconfirmed && !composing.current &&
      !queuedExit.current && !quitConfirmed.current && current() && cleanExportSource(dialog, source.saver, field.current)
    return run('正在核对已保存正文', () => navigateExport(dialog, target, valid, native.refreshProject, id => activate(dialog, id)))
  }
  function editExport(selected: Work, target: ReaderLocation, current: () => boolean, after: () => void) {
    return verifiedTarget(selected, target, current, (dialog, id) => {
      // Keep the existing editor and its undo history on a same-chapter hit.
      if (id !== dialog.chapterId) choose(dialog.project, selected, id)
      closeExport(false)
      after()
    })
  }
  type Reveal = (updated: Work, target: ReaderLocation) => void
  const adoption = session.current?.view === view ? session.current.adoption : undefined
  function applyAdoption(s: Session, result: AdoptionResult, after: Reveal) {
    s.adoption = result.step
    updateWork(updates, s, result.work)
    // Keep CR, LF and CRLF exact even if the LF-only textarea looks identical.
    s.saver!.change(result.target.chapter.text)
    setMessage('')
    after(result.work, result.target)
  }
  async function adoptExternal(selected: Work, edit: AdoptionEdit, current: () => boolean, after: Reveal) {
    if (exportDialog?.mode !== 'compare' || selected !== exportDialog.work) return false
    const result = prepareAdoption(selected, edit)
    if (!result) return false
    const { target, rawStart, removed, inserted } = edit
    const original = target.chapter.text
    const valid = () => current() && edit.target === target && target.chapter.id === result.step.chapterId &&
      target.chapter.text === original && edit.rawStart === rawStart && edit.removed === removed && edit.inserted === inserted
    return verifiedTarget(selected, target, valid, (dialog, id) => {
      // A programmatic raw edit must start with no native or linked undo
      // entries pointing to the pre-adoption text, even in the same chapter.
      choose(dialog.project, selected, id)
      closeExport(false)
      applyAdoption(session.current!, result, after)
    })
  }
  function stepAdoption(redo: boolean, after: Reveal) {
    const s = session.current, area = field.current
    if (!adoption || adoption.kind !== (redo ? 'redo' : 'undo') || !s?.work || !s.saver ||
        s.adoption !== adoption || s.chapterId !== adoption.chapterId || s.view !== view ||
        s.saver.state.revision !== s.work.revision || s.saver.awaitingExitDecision || s.recovery?.unconfirmed ||
        s.project.drafts?.length || s.project.creativeDrafts?.length || composing.current || transition.current ||
        queuedExit.current || quitConfirmed.current || blockedExit || exportOpen.current || document.querySelector('dialog[open]') ||
        !area?.isConnected || area.readOnly || area.dataset.document !== s.chapterId || area.dataset.view !== String(view)) return false
    const chapter = active(s)
    if (!chapter || area.value !== editorText(chapter.text)) return false
    const result = reverseAdoption(s.work, adoption)
    if (!result) return false
    // Until the linked views repaint, a native close must not flush the
    // previous textarea value back over the new raw draft.
    field.current = null
    applyAdoption(s, result, after)
    return true
  }
  function exportDraft() {
    return run('正在另存副本', async () => {
      const current = session.current
      if (!current?.work) return false
      const item = active(current)
      if (!item) return false
      const path = await native.export(current.work.title + ' - ' + item.title, item.text)
      if (path) setMessage('已另存 UTF-8 副本　' + path)
      return !!path
    })
  }
  async function leave(destination: Leave, discard = false) {
    return run('正在安全关闭', async () => {
      if (!discard && !(await flush(false, true))) {
        if (session.current?.saver?.state.status === 'error') setBlockedExit(destination)
        return false
      }
      if (discard && session.current?.saver && !await session.current.saver.abandon()) {
        setMessage('未能核销暂存草稿，重新打开项目时可以再次核对。')
      }
      // A successful save retires the unsaved-draft dialog even if Windows
      // cannot close the window. The author can request close again.
      if (!discard) {
        rememberPosition()
        setBlockedExit(null)
      }
      if (destination === 'quit') {
        // The native close request is still pending even after an unsuccessful save.
        await native.closeReady()
        quitConfirmed.current = true
      } else if (session.current) {
        await native.close(session.current.project.id)
        session.current.saver?.dispose()
        session.current = null
        setProject(null)
        setWork(null)
        setSaving(fresh)
        await refreshLibrary()
      }
      if (discard) setBlockedExit(null)
      return true
    })
  }
  close.current = () => {
    if (externalClose.current) { externalClose.current(); return }
    if (quitConfirmed.current) return
    if (transition.current) { queuedExit.current = true; return }
    if (inStory.current) {
      setMessage('请完成当前编辑并关闭故事工具，再退出。')
      return
    }
    if (managing.current) {
      setMessage('请完成备份任务并关闭备份面板，再退出。')
      return
    }
    if (document.querySelector('.work-center dialog[open]')) {
      setMessage('请先完成或取消作品编辑。')
      return
    }
    if (pendingPlanning.current) {
      setMessage('请先完成或取消故事规划中的编辑，再关闭故事规划窗口。')
      return
    }
    if (exportOpen.current) {
      setMessage(exportOpen.current.mode === 'compare' ? '请先关闭对照面板，再退出。' : '请先完成或取消导出，关闭导出面板后再退出。')
      return
    }
    if (pendingHistory.current) {
      setMessage('请先完成当前操作或关闭对话框，再退出。')
      return
    }
    // A clean manuscript says nothing about an edited title in a modal. Keep
    // the dialog mounted, including after a failed structural transaction.
    if (pendingChapterName.current) {
      setError(chapterPending)
      return
    }
    if (!blockedExit && !session.current?.saver?.awaitingExitDecision) void leave('quit')
  }

  return {
    resumeEnabled, setResume,
    storyTool, enterStory, closeStory,
    enterOverview, openAuxiliary, selectWorkspaceTarget, prepareBackups, closeBackups, backups, applyUpgrade, dismissUpgrade, upgrade, reloadProject,
    prepareExport, finishExport, editExport, adoptExternal, adoptionStep: adoption?.kind, stepAdoption,
    adoptionLabel: (adoption?.kind === 'undo' ? '撤销' : '重做') + (adoption?.rewrite ? '改写' : '采纳'),
    exporting: !!exportDialog, comparing: exportDialog?.mode === 'compare',
    ready, library, project, work, chapter, view, field, composing, busy, saving, error, failedUpgrade, message, blockedExit, externalClose,
    currentDocument: () => { const s=session.current; return s?.work ? {projectId:s.project.id,work:s.work,chapterId:s.chapterId,view:s.view} : undefined },
    acceptMergeWork: (updated:Work,chapterId:string) => {
      const s=session.current; const previous=s?.work
      if(!s||!previous||updated.id!==previous.id||updated.documentId!==previous.documentId||updated.revision<previous.revision||!updated.chapters.some(c=>c.id===chapterId&&!c.archived)) throw new Error('MERGE_TARGET_MISMATCH')
      choose({...s.project,works:s.project.works.map(w=>w.documentId===updated.documentId?updated:w)},updated,chapterId)
    },
    openDocument: (action:()=>Promise<void>) => run('正在打开文档',async()=>{ if (!await flush(true)) return false; await action(); return true }),
    checkpoint, historyRefresh, resolveCreative, nameVersion, starVersion, restoreVersion, resolveDraft, undoStructure,
    undo: saving.status === 'clean' && reversible?.view===view && reversible.revision===work?.revision ? reversible.action : undefined,
    markHistoryDialog: (open:boolean) => { pendingHistory.current = open },
    open, openRecent, run, select, navigateDocument, selectChapter, selectLinkedChapter, editChapter, replaceChapters, createWork, change, composition, saveNow, exportDraft, leave, refreshLibrary, openPlanning,
    markPlanningDialog: (open:boolean) => { pendingPlanning.current = open },
    markChapterName: (pending:boolean) => { pendingChapterName.current = pending },
    clearError: () => setError(''), fail: setError, notice: setMessage,
    cancelExit: () => {
      if (transition.current) return
      session.current?.saver?.cancelExit()
      setBlockedExit(null)
      setError('')
    },
  }
}

export type Writer = ReturnType<typeof useWriter>
