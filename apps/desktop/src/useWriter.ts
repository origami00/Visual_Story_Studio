import { useEffect, useRef, useState } from 'react'
import { Autosave, type SaveState } from './autosave'
import { applyEditorChange } from './lineEndings'
import { explain, native, type Project, type ProjectSummary, type Work } from './native'

type Session = { project: Project; work: Work | null; saver: Autosave | null }
type Leave = 'quit' | 'library'
const fresh: SaveState = { status: 'clean', revision: 0 }
const finishComposition = '请先完成输入法组词，再保存或切换。'

// Serialise all transitions that can retire an editor. No change in visibility
// or native binding is allowed to race a pending save or an unfinished IME input.
export function useWriter() {
  const [ready, setReady] = useState(false)
  const [library, setLibrary] = useState<ProjectSummary[]>([])
  const [project, setProject] = useState<Project | null>(null)
  const [work, setWork] = useState<Work | null>(null)
  const [saving, setSaving] = useState<SaveState>(fresh)
  const [busy, setBusy] = useState('')
  const [problem, setError] = useState<string | SaveState>('')
  const [message, setMessage] = useState('')
  const [blockedExit, setBlockedExit] = useState<Leave | null>(null)
  // A save notice belongs to one failed attempt. A retry, even an automatic
  // one, replaces its state without hiding unrelated project or export errors.
  const error = typeof problem === 'string' ? problem :
    problem === saving && saving.status === 'error' && !blockedExit
      ? `${explain(saving.error)} 当前正文仍保留在窗口中，可重试或另存副本。`
      : ''
  const session = useRef<Session | null>(null)
  const field = useRef<HTMLTextAreaElement>(null)
  const composing = useRef(false)
  const transition = useRef(false)
  const queuedExit = useRef(false)
  const quitConfirmed = useRef(false)
  const close = useRef<() => void>(() => {})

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

  function choose(next: Project, selected: Work | null) {
    session.current?.saver?.dispose()
    composing.current = false
    const current: Session = { project: next, work: selected, saver: null }
    session.current = current
    setProject(next)
    setWork(selected)
    setSaving(selected ? { status: 'clean', revision: selected.revision } : fresh)
    if (!selected) return
    const write = (text:string, revision:number, commandId:string) =>
      native.save(next.id, selected.documentId, text, revision, commandId)
    const checkReceipt = (text:string, revision:number, commandId:string, previous:string) =>
      native.checkReceipt(next.id, selected.documentId, text, revision, commandId, previous)
    current.saver = new Autosave(selected.text, selected.revision, write, state => {
      if (session.current !== current || !current.work) return
      setSaving(state)
      if (state.revision !== current.work.revision) {
        updateWork(current, { ...current.work, revision: state.revision, updatedAt: Date.now() })
      }
    }, checkReceipt)
  }
  function updateWork(current: Session, updated: Work) {
    current.work = updated
    current.project = { ...current.project, works: current.project.works.map(w => w.id === updated.id ? updated : w) }
    setWork(updated)
    setProject(current.project)
  }
  function change(value: string) {
    const current = session.current
    if (!current?.work || current.work.text === value) return
    const text = applyEditorChange(current.work.text, value)
    if (current.work.text === text) return
    updateWork(current, { ...current.work, text })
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
  async function flush(reportFailure = false) {
    if (composing.current) {
      setError(finishComposition)
      return false
    }
    if (field.current && field.current.dataset.document === session.current?.work?.documentId) change(field.current.value)
    const saver = session.current?.saver
    if (!saver) return true
    const saved = await saver.flush()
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
          if (ok) queueMicrotask(() => close.current())
          else setMessage('操作尚未完成，窗口已保留。')
        }
      }
      queuedExit.current = false
    }
  }
  function open(action:()=>Promise<Project | null>, after?:()=>void) {
    return run('正在打开项目', async () => {
      const next = await action()
      if (!next) return false
      choose(next, next.works[0] ?? null)
      return true
    }, after)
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
  function select(workId:string, after:()=>void) {
    return run('正在切换作品', async () => {
      const current = session.current
      if (!current || !await flush()) return false
      const next = current.project.works.find(w => w.id === workId)
      if (!next) throw new Error('作品已不可用。')
      if (current.work?.id !== next.id) choose(current.project, next)
      return true
    }, after)
  }
  async function saveNow() {
    if (transition.current) return false
    // Manual saves share the autosave queue. Never steal focus or swallow
    // keystrokes while a slow disk is committing the preceding change.
    const origin = session.current
    setError('')
    const saved = await flush()
    if (saved && origin && origin === session.current && !transition.current && origin.saver?.state.status === 'clean') {
      setMessage('正文已保存到项目目录。')
      setBlockedExit(null)
    }
    return saved
  }
  function exportDraft() {
    return run('正在另存副本', async () => {
      const item = session.current?.work
      if (!item) return false
      const path = await native.export(item.title, item.text)
      if (path) setMessage('已另存 UTF-8 副本　' + path)
      return !!path
    })
  }
  async function leave(destination: Leave, discard = false) {
    return run('正在安全关闭', async () => {
      if (!discard && !(await flush())) {
        if (session.current?.saver?.state.status === 'error') setBlockedExit(destination)
        return false
      }
      // A successful save retires the unsaved-draft dialog even if Windows
      // cannot close the window. The author can request close again.
      if (!discard) setBlockedExit(null)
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
    if (quitConfirmed.current) return
    if (transition.current) { queuedExit.current = true; return }
    if (!blockedExit) void leave('quit')
  }

  return {
    ready, library, project, work, field, composing, busy, saving, error, message, blockedExit,
    open, run, select, createWork, change, composition, saveNow, exportDraft, leave, refreshLibrary,
    clearError: () => setError(''), fail: setError, notice: setMessage,
    cancelExit: () => { setBlockedExit(null); setError('') },
  }
}

export type Writer = ReturnType<typeof useWriter>
