import { useLayoutEffect, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { addFunction, currentRecord, describeRecord, EventFields, validate, type EditAction } from './EventFields'
import { mutateEventGraph, readEventGraph, type EventAction, type EventGraph, type EventRequest, type EventWorkspaceProps } from './types'

interface Props extends Omit<EventWorkspaceProps, 'onClose'> {
  initial: EditAction
  graph: EventGraph
  onDismiss: () => void
  onSaved: (snapshot: EventGraph, action: EventAction) => void
  onRefresh: (snapshot: EventGraph) => void
}

function removal(action: EditAction): EventAction | undefined {
  if (action.kind === 'putRelation') return {kind: 'removeRelation', id: action.relation.id}
  if (action.kind === 'putWorkLink') return {kind: 'removeWorkLink', eventId: action.link.eventId, workId: action.link.workId}
}

const failures: Record<string, string> = {
  COMMAND_PERMISSION_DENIED: '项目拒绝写入。请检查项目目录权限后重试。',
  COMMAND_INVALID: '项目拒绝了这项更改。请核对输入与关联对象。',
  PROJECT_BUSY: '项目正忙。请稍后重试。',
  MIGRATION_SQL_FAILED: '写入失败。请检查项目可写且磁盘空间充足。',
  TARGET_NOT_FOUND: '当前项目中找不到关联对象。请重新核对项目数据。',
  IDEMPOTENCY_KEY_REUSED: '保存标识已用于其他更改。请保留输入，重新核对项目。',
}

export function EventEditor({initial, graph, works, documentId, projectId, onDismiss, onSaved, onRefresh, onDirtyChange}: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const original = useRef(initial)
  const revision = useRef(graph.revision)
  const lastRequest = useRef<EventRequest | null>(null)
  const lock = useRef(false)
  const [draft, setDraft] = useState(initial)
  const [addition, setAddition] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const [uncertain, setUncertain] = useState(false)
  const [conflict, setConflict] = useState(false)
  const [latest, setLatest] = useState<EventGraph | null>(null)
  const [confirm, setConfirm] = useState<'discard' | 'remove' | null>(null)
  const existing = !!currentRecord(original.current, graph)
  const changed = addition !== '' || JSON.stringify(draft) !== JSON.stringify(original.current)
  const protectedDraft = changed || busy || uncertain || conflict
  const noun = initial.kind === 'putEvent' ? '事件' : initial.kind === 'putWorkLink' ? '作品使用' : '关系'
  const heading = existing ? '编辑' + noun : '添加' + noun
  const dirtyCallback = useRef(onDirtyChange)
  dirtyCallback.current = onDirtyChange

  useLayoutEffect(() => {
    const modal = dialog.current!
    modal.showModal()
    return () => { modal.close(); dirtyCallback.current?.(false) }
  }, [])
  useLayoutEffect(() => {
    dirtyCallback.current?.(protectedDraft)
    if (!protectedDraft) return
    function guard(e: BeforeUnloadEvent) { e.preventDefault(); e.returnValue = '' }
    window.addEventListener('beforeunload', guard)
    return () => window.removeEventListener('beforeunload', guard)
  }, [protectedDraft])

  function requestDismiss() {
    if (lock.current) return
    if (confirm) setConfirm(null)
    else if (protectedDraft) setConfirm('discard')
    else onDismiss()
  }
  async function save(action: EventAction) {
    if (lock.current) return
    if (action.kind === 'putEvent' || action.kind === 'putRelation' || action.kind === 'putWorkLink') {
      const message = validate(action)
      if (message) { setError(message); return }
    }
    const previous = lastRequest.current
    const request = previous && previous.expectedRevision === revision.current &&
      JSON.stringify(previous.action) === JSON.stringify(action) ? previous :
      {projectId, documentId, expectedRevision: revision.current, commandId: crypto.randomUUID(), action}
    lastRequest.current = request
    lock.current = true
    dirtyCallback.current?.(true)
    setBusy(true)
    setError('')
    try {
      const result = await mutateEventGraph(request)
      onSaved(result, action)
    } catch (failure) {
      const code = failure instanceof Error ? failure.message : String(failure)
      if (code === 'REVISION_CONFLICT') {
        setUncertain(false)
        setConflict(true)
        setError('磁盘上的事件网络已更新。你的输入仍在这里，请先对照最新版本。')
      } else if (Object.hasOwn(failures, code)) {
        setUncertain(false)
        setError(failures[code])
      } else {
        setUncertain(true)
        setError('暂时无法确认保存结果。核对时会重用原保存标识。')
      }
    } finally {
      lock.current = false
      setBusy(false)
    }
  }
  async function compare() {
    if (lock.current) return
    lock.current = true
    dirtyCallback.current?.(true)
    setBusy(true)
    try {
      const result = await readEventGraph(projectId)
      setLatest(result)
      setError('')
    } catch {
      setError('无法读取最新版本。请保留当前输入后重试。')
    } finally {
      lock.current = false
      setBusy(false)
    }
  }

  function acceptBase() {
    if (!latest) return
    revision.current = latest.revision
    lastRequest.current = null
    onRefresh(latest)
    setConflict(false)
    setLatest(null)
    setError('')
  }

  const comparable = latest && currentRecord(draft, latest)
  const remove = existing && removal(original.current)
  return <dialog className="ev-dialog" aria-label={heading} ref={dialog}
    onCancel={e => { e.preventDefault(); e.stopPropagation(); requestDismiss() }}
    onKeyDown={e => {
      e.stopPropagation()
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault()
        if (!busy && !confirm && !conflict && !uncertain) void save(addFunction(draft, addition))
      }
    }}>
    <div className="ev-dialog-head"><h2>{heading}</h2><button type="button" aria-label="关闭编辑" disabled={busy}
      onClick={requestDismiss}><Icon name="close"/></button></div>
    {confirm ? <div className="ev-confirm" role="group" aria-label="确认操作">
      <h3>{confirm === 'discard' ? '放弃当前编辑？' : '移除这项关联？'}</h3>
      <p>{confirm === 'discard' ? (uncertain ? '上次提交结果仍待核对。关闭后将丢弃本地输入。' : '关闭后，这次未保存的更改将丢失。') :
        (initial.kind === 'putWorkLink' ? '将从这部作品解除使用，项目中的事件及其他作品使用会保留。' : '将移除所选有向关系，两端事件会保留。')}</p>
      <div className="ev-actions"><button type="button" autoFocus onClick={() => setConfirm(null)}>继续编辑</button>
        <button type="button" className="ev-danger" onClick={() => {
          if (confirm === 'discard') onDismiss()
          else if (remove) { setConfirm(null); void save(remove) }
        }}>{confirm === 'discard' ? '放弃更改' : '确认移除'}</button></div>
    </div> : <form onSubmit={e => { e.preventDefault(); if (!conflict && !uncertain) void save(addFunction(draft, addition)) }}>
      <fieldset disabled={busy || uncertain}><EventFields draft={draft} setDraft={setDraft} graph={graph} works={works}
        existing={existing} addition={addition} onAddition={setAddition}/></fieldset>
      {error && <p role="alert" className="ev-error">{error}</p>}
      {latest && <div className="ev-comparison"><h3>磁盘版本 · {latest.revision}</h3>
        <pre>{comparable ? describeRecord(comparable, latest, works) : '最新版本中没有这项记录。'}</pre>
        <p>采用此版本为基础后，可继续调整上方输入，再保存。</p></div>}
      <div className="ev-actions">
        {remove && !uncertain && !conflict && <button type="button" className="ev-delete" disabled={busy}
          onClick={() => setConfirm('remove')}><Icon name="trash" size={14}/>移除{noun}</button>}
        <button type="button" disabled={busy} onClick={requestDismiss}>取消</button>
        {conflict ? <button key="conflict" type="button" className="ev-primary" disabled={busy}
          onClick={e => { e.preventDefault(); if (latest) acceptBase(); else void compare() }}>{latest ? '以此版本继续编辑' : '对照最新版本'}</button> :
          uncertain ? <button key="retry" type="button" className="ev-primary" disabled={busy}
            onClick={() => { if (lastRequest.current) void save(lastRequest.current.action) }}>核对并重试</button> :
          <button key="submit" type="submit" className="ev-primary" disabled={busy || (existing && !changed)}>
            <Icon name="saved" size={15}/>{busy ? '正在保存…' : '保存' + noun}</button>}
      </div>
    </form>}
  </dialog>
}
