import { useLayoutEffect, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { current, nouns, remove, summary, validate } from './model'
import { TimelineFields } from './TimelineFields'
import { mutateTimelineGraph, readTimelineGraph, type TimelineAction, type TimelineEdit, type TimelineGraph, type TimelineRequest, type TimelineWorkspaceProps } from './types'

interface Props extends Omit<TimelineWorkspaceProps,'onClose'> {
  initial: TimelineEdit
  graph: TimelineGraph
  dismiss: () => void
  saved: (snapshot:TimelineGraph, action:TimelineAction) => void
  refresh: (snapshot:TimelineGraph) => void
}
const messages: Record<string,string> = {
  CALENDAR_DEFINITION_IN_USE:'已有时位使用这份历法。可复制为新历法，再修改纪元、单位或换算规则。',
  COMMAND_INVALID: '项目拒绝了这项更改。请核对字段与对象。',
  TARGET_NOT_FOUND: '项目中找不到相关对象。请重新核对时间网络。',
  COMMAND_PERMISSION_DENIED: '当前项目拒绝写入。请检查目录权限后重试。',
  TIMELINE_SCOPE_INVALID: '所选对象的世界、时间线或事件归属不匹配。',
  TIMELINE_REFERENCED: '其他记录仍在使用这项内容。请先处理引用。',
  IDEMPOTENCY_KEY_REUSED: '保存标识发生冲突。请保留输入并核对项目。',
  PROJECT_BUSY: '项目正忙。请稍后重试。',
  MIGRATION_SQL_FAILED: '写入失败。请检查磁盘空间和目录权限。',
}

export function TimelineEditor({initial,graph,projectId,documentId,dismiss,saved,refresh,onDirtyChange}: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const base = useRef(graph.revision)
  const last = useRef<TimelineRequest | null>(null)
  const lock = useRef(false)
  const [draft,setDraft] = useState(initial)
  const [busy,setBusy] = useState(false)
  const [outcome,setOutcome] = useState<'editing'|'unknown'|'conflict'>('editing')
  const [remote,setRemote] = useState<TimelineGraph | null>(null)
  const [error,setError] = useState('')
  const [confirm,ask] = useState<'discard'|'remove'|null>(null)
  const dirty = JSON.stringify(initial) !== JSON.stringify(draft)
  const protectedDraft = dirty || busy || outcome !== 'editing'
  const callback = useRef(onDirtyChange)
  callback.current = onDirtyChange
  const existing = !!current(initial,graph)
  const noun = nouns[initial.kind]
  const title = (existing ? '编辑' : '添加') + noun
  useLayoutEffect(() => {
    const modal = dialog.current!
    modal.showModal()
    return () => { modal.close(); callback.current?.(false) }
  }, [])
  useLayoutEffect(() => {
    callback.current?.(protectedDraft)
    if (!protectedDraft) return
    const guard = (e: BeforeUnloadEvent) => { e.preventDefault(); e.returnValue = '' }
    window.addEventListener('beforeunload', guard)
    return () => window.removeEventListener('beforeunload',guard)
  }, [protectedDraft])
  function close() {
    if (lock.current) return
    if (confirm) ask(null)
    else if (protectedDraft) ask('discard')
    else dismiss()
  }
  async function write(action: TimelineAction) {
    if (lock.current) return
    if (action.kind === draft.kind) {
      const reason = validate(draft,graph)
      if (reason) { setError(reason); return }
    }
    const old = last.current
    const request = old && old.expectedRevision === base.current && JSON.stringify(old.action) === JSON.stringify(action)
      ? old : {projectId,documentId,expectedRevision:base.current,commandId:crypto.randomUUID(),action}
    last.current = request
    lock.current = true
    callback.current?.(true)
    setBusy(true)
    setError('')
    try {
      saved(await mutateTimelineGraph(request),action)
    } catch (e) {
      const code = e instanceof Error ? e.message : String(e)
      if (code === 'REVISION_CONFLICT') {
        setOutcome('conflict'); setError('时间网络已被更新。你的输入仍在这里，请先核对磁盘版本。')
      } else if (Object.hasOwn(messages,code)) {
        setOutcome('editing'); setError(messages[code])
      } else {
        setOutcome('unknown'); setError('暂时无法确认结果。核对时将重用同一保存标识。')
      }
    } finally { lock.current = false; setBusy(false) }
  }
  async function compare() {
    if (lock.current) return
    lock.current = true
    setBusy(true)
    try { setRemote(await readTimelineGraph(projectId)); setError('') }
    catch { setError('无法读取磁盘版本。请保留输入后重试。') }
    finally { lock.current = false; setBusy(false) }
  }
  function useRemote() {
    if (!remote) return
    base.current = remote.revision
    last.current = null
    refresh(remote)
    setRemote(null)
    setOutcome('editing')
  }
  const latest = remote && current(draft,remote)
  return <dialog className="ev-dialog tl-dialog" aria-label={title} ref={dialog}
    onCancel={e => { e.preventDefault(); e.stopPropagation(); close() }}
    onKeyDown={e => {
      e.stopPropagation()
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault()
        if (!busy && !confirm && outcome === 'editing' && !e.nativeEvent.isComposing) void write(draft)
      }
    }}>
    <div className="ev-dialog-head"><h2>{title}</h2><button type="button" disabled={busy} aria-label="关闭编辑" onClick={close}><Icon name="close"/></button></div>
    {confirm ? <div className="ev-confirm"><h3>{confirm === 'discard' ? '放弃当前编辑？' : initial.kind==='putCalendar'?'归档这项历法？':'移除这项' + noun + '？'}</h3>
      <p>{confirm === 'discard' ? (outcome === 'unknown' ? '提交结果尚待核对。关闭后将丢弃本地输入。' : '关闭后，这次未保存的更改将丢失。') :
        initial.kind==='putCalendar'?'已登记的时位会保留历法引用。归档历法不再用于新时位。':'项目会检查依赖。其他记录仍在使用时，将保留这项内容。'}</p>
      <div className="ev-actions"><button type="button" autoFocus onClick={() => ask(null)}>继续编辑</button>
        <button type="button" className="ev-danger" onClick={() => {
          if (confirm === 'discard') dismiss()
          else { ask(null); void write(remove(initial)) }
        }}>{confirm === 'discard' ? '放弃更改' : initial.kind==='putCalendar'?'确认归档':'确认移除'}</button></div></div> :
    <form onSubmit={e => { e.preventDefault(); if (outcome === 'editing') void write(draft) }}>
      <fieldset disabled={busy || outcome === 'unknown'}><TimelineFields draft={draft} set={setDraft} graph={graph} existing={existing}/></fieldset>
      {error && <p className="ev-error" role="alert">{error}</p>}
      {remote && <div className="ev-comparison"><h3>磁盘版本 · {remote.revision}</h3>
        <pre>{latest ? summary(latest,remote).filter(Boolean).join('\n') : '最新版本没有这项记录。'}</pre>
        <p>采用此版本为基础后，可调整上方输入，再保存。</p></div>}
      <div className="ev-actions">{existing && (initial.kind!=='putCalendar'||initial.calendar.status!=='archived') && outcome === 'editing' &&
        <button type="button" disabled={busy} className="ev-delete" onClick={() => ask('remove')}><Icon name="trash" size={14}/>{initial.kind==='putCalendar'?'归档':'移除'}{noun}</button>}
        <button type="button" disabled={busy} onClick={close}>取消</button>
        {outcome === 'conflict' ? <button key="compare" type="button" className="ev-primary" disabled={busy}
          onClick={e => { e.preventDefault(); if (remote) useRemote(); else void compare() }}>{remote ? '以此版本继续编辑' : '对照磁盘版本'}</button> :
          outcome === 'unknown' ? <button key="retry" type="button" className="ev-primary" disabled={busy}
            onClick={() => { if (last.current) void write(last.current.action) }}>核对并重试</button> :
          <button key="save" type="submit" className="ev-primary" disabled={busy || (existing && !dirty)}>
            <Icon name="saved" size={14}/>{busy ? '正在保存…' : '保存' + noun}</button>}
      </div>
    </form>}
  </dialog>
}
