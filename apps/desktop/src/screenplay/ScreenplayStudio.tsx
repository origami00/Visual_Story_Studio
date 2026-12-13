import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import type { ScriptLocation } from '../search/screenplayLocation'
import { explain } from '../native'
import { Icon, type IconName } from '../Icons'
import { ElementInspector } from './ElementInspector'
import { SceneNavigator } from './SceneNavigator'
import { SceneReferences } from './SceneReferences'
import type { ScriptReferences } from './references'
import { sceneIndex } from './scenes'
import { ScriptBody } from './ScriptBody'
import { ScriptExchange, type FountainFiles } from './ScriptExchange'
import { ScriptProof } from './ScriptProof'
import { kindLabels, kinds, type CharacterOption, type Element, type Kind } from './model'
import { ScriptSession, ScriptSessionError, type ScriptHost, type ScriptSnapshot } from './session'
import { newKey, useScriptDraft, type ScriptGuard } from './useScriptDraft'
import './screenplay.css'

export interface ScreenplayProps {
  initialLocation?: ScriptLocation
  initial: ScriptSnapshot
  host: ScriptHost
  references?: ScriptReferences
  characters?: readonly CharacterOption[]
  files?: FountainFiles
  onGuardChange?: (guard: ScriptGuard) => void
  onClose?: () => void
  autoSaveMs?: number
  closeRequest?: number
}

interface OpenDocument {
  initial: ScriptSnapshot
  session: ScriptSession
  files?: FountainFiles
}

const noCharacters: readonly CharacterOption[] = []

function openDocument({ initial, host, characters = noCharacters, files }: ScreenplayProps): OpenDocument | string {
  try {
    const session = new ScriptSession(initial, host, newKey, characters)
    return { initial: structuredClone(initial), session, files }
  } catch (error) {
    return error instanceof ScriptSessionError ? error.message : '无法读取剧本，请返回作品并重新打开。'
  }
}

// One mount owns one verified projection. The shell must consult the guard and
// explicitly remount on document switch. Changing props never retargets a write.
export function ScreenplayStudio(props: ScreenplayProps) {
  const [opened] = useState(() => openDocument(props))
  if (typeof opened === 'string') return <div className="sp-invalid" role="alert">{opened}
    {props.onClose && <button type="button" onClick={props.onClose}>返回作品</button>}
  </div>
  const from = opened.initial, to = props.initial
  const switched = !to || from.kind !== to.kind || from.documentId !== to.documentId ||
    from.workId !== to.workId || from.projectId !== to.projectId
  const characters = switched ? noCharacters : props.characters ?? noCharacters
  return <Workspace {...props} {...opened} characters={characters} switched={switched}/>
}

const modes = { edit: '编辑', read: '阅读', print: '打印预览' } as const
type Mode = keyof typeof modes
type Side = 'scenes' | 'details'

function Tool({ title, icon, disabled, action }: {
  title: string; icon: IconName; disabled?: boolean; action: () => void
}) {
  return <button type="button" title={title} aria-label={title} disabled={disabled} onClick={action}>
    <Icon name={icon}/>
  </button>
}

function Workspace({ initial, initialLocation, characters, session, switched, files, references, onClose, onGuardChange, autoSaveMs, closeRequest }:
  ScreenplayProps & OpenDocument & { switched: boolean; characters: readonly CharacterOption[] }) {
  // Apply a navigation target only on this editor's initial mount. Subsequent
  // saves, cast refreshes, and history restoration must not steal the caret.
  const [opening] = useState(() => initialLocation?.kind === 'line' ? initialLocation : null)
  const property = opening && opening.field !== 'text' ? opening : null
  const start = opening ? { key: opening.key, ...(property ? {start: 0, end: 0} : opening.range) } : undefined
  const draft = useScriptDraft(session, initial.lines, start, opening?.field === 'text')
  const { frame, guard, history, composing, save } = draft
  useLayoutEffect(() => {
    try { session.setCharacters(characters) }
    catch (error) { draft.notify(error instanceof ScriptSessionError ? error.message : '人物档案不可用。') }
  }, [session, characters])
  const scenes = useMemo(() => sceneIndex(frame.lines), [frame.lines])
  const index = frame.lines.findIndex(line => line.key === frame.selection.key)
  const active = frame.lines[index]
  const [mode, setMode] = useState<Mode>('edit')
  const [side, setSide] = useState<Side | null>(property ? 'details' : null)
  const [dialog, setDialog] = useState<'import' | 'export' | null>(null)
  const [fileBusy, setFileBusy] = useState(false)
  const [releasing,setReleasing]=useState(false)
  const [confirmation, showConfirmation] = useState<'close' | 'discard' | Element | null>(null)
  const closeToken = useRef(0)
  function setConfirm(next: typeof confirmation) {
    closeToken.current++
    showConfirmation(next)
  }
  const confirm = typeof confirmation === 'string' ? confirmation : confirmation === active ? 'remove' : null
  const toolbar = useRef<HTMLSelectElement>(null)
  const root = useRef<HTMLElement>(null)
  useLayoutEffect(() => {
    if (!property) return
    const fields = root.current!.querySelectorAll<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>('[data-sp-property]')
    const control = Array.from(fields).find(field => field.dataset.spProperty === property.field)
    if (!control || control.disabled) {
      draft.notify('未找到对应的剧本属性，请重新搜索。')
      return
    }
    control.focus({preventScroll: true})
    if (!(control instanceof HTMLSelectElement)) control.setSelectionRange(property.range.start, property.range.end)
    control.scrollIntoView({block: 'nearest'})
  }, [property])
  const busy = guard.busy || fileBusy
  const savingBlocked = busy || guard.composing || switched
  const editMode = mode === 'edit'
  const readOnly = !!active.readOnly
  const status = switched ? '请先处理原剧本' : guard.busy ? '正在保存…'
    : guard.pending ? '待核对保存结果' : guard.dirty ? '有未保存改动' : '已保存'

  const guardCallback = useRef(onGuardChange)
  const subscribed = !!onGuardChange
  useLayoutEffect(() => { guardCallback.current = onGuardChange })
  useLayoutEffect(() => {
    guardCallback.current?.({ dirty: guard.dirty, pending: guard.pending, busy, revision: guard.revision,
      composing: guard.composing })
  }, [guard.dirty, guard.pending, busy, guard.revision, guard.composing, subscribed])
  useLayoutEffect(() => {
    setConfirm(null)
    return () => { closeToken.current++ }
  }, [frame.lines, active.key, switched])

  useEffect(() => {
    if (!autoSaveMs || !Number.isFinite(autoSaveMs) || autoSaveMs < 0 || !guard.dirty ||
        guard.pending || draft.failure || savingBlocked || dialog || confirm) return
    const timer = window.setTimeout(() => void save(), Math.max(250, autoSaveMs))
    return () => window.clearTimeout(timer)
  }, [frame.lines, guard.dirty, guard.pending, draft.failure, draft.checkpointVersion, savingBlocked, autoSaveMs, save, dialog, confirm])

  useEffect(() => {
    const area = root.current!
    function historyInput(event: InputEvent) {
      if (!(event.target instanceof HTMLTextAreaElement) || !event.target.dataset.spKey ||
          (event.inputType !== 'historyUndo' && event.inputType !== 'historyRedo')) return
      event.preventDefault()
      draft.step(event.inputType === 'historyUndo' ? 'undo' : 'redo')
    }
    area.addEventListener('beforeinput', historyInput)
    return () => area.removeEventListener('beforeinput', historyInput)
  })

  function jump(key: string, offset = 0) {
    if (composing()) return
    setConfirm(null)
    setSide(null)
    setMode('edit')
    draft.jump(key, offset)
  }
  function changeMode(next: Mode) {
    if (composing() || next === mode) return
    setConfirm(null)
    setSide(null)
    if (next === 'edit') draft.restoreFocus()
    setMode(next)
  }
  async function finishClose(){
    if(composing()||busy)return
    const intent=++closeToken.current
    setFileBusy(true);setReleasing(true)
    try{await session.releaseDraft();if(closeToken.current===intent)onClose?.()}
    catch(error){draft.notify(explain(error))}
    finally{setFileBusy(false);setReleasing(false)}
  }
  function close() {
    if (composing() || busy) return
    if (guard.dirty || guard.pending) setConfirm('close')
    else void finishClose()
  }
  const lastCloseRequest = useRef(closeRequest)
  useEffect(() => {
    if (lastCloseRequest.current !== closeRequest) { lastCloseRequest.current = closeRequest; close() }
  }, [closeRequest])
  function keyboard(event: KeyboardEvent) {
    // Prevent the enclosing novel editor from consuming screenplay commands.
    event.stopPropagation()
    const command = event.ctrlKey || event.metaKey
    const saveKey = command && event.code === 'KeyS'
    if (saveKey) event.preventDefault()
    if (dialog || event.defaultPrevented && !saveKey || composing() ||
        event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return
    if (saveKey) {
      if (!event.repeat && !savingBlocked && !event.altKey && !event.shiftKey) void save()
      return
    }
    if (event.key === 'Escape') {
      if (confirm) setConfirm(null)
      else if (side) setSide(null)
      else if (!editMode) changeMode('edit')
      else if (event.target instanceof HTMLTextAreaElement && event.target.dataset.spKey)
        toolbar.current?.focus()
      return
    }
    if (!editMode) return
    const input = event.target instanceof HTMLInputElement || event.target instanceof HTMLSelectElement ||
      (event.target instanceof HTMLTextAreaElement && !event.target.dataset.spKey)
    if (input || !command || event.altKey) return
    if (event.code === 'KeyZ' || event.code === 'KeyY') {
      event.preventDefault()
      draft.step(event.code === 'KeyY' || event.shiftKey ? 'redo' : 'undo')
    }
  }

  return <section className="sp-studio" inert={releasing} aria-label="剧本工作区" ref={root}
    onKeyDown={keyboard} onCompositionStart={event => {
      setConfirm(null)
      draft.startComposition(event.target)
    }}
    onCompositionEnd={event => draft.endComposition(event.target)}
    onPointerDownCapture={event => {
      if (composing() && (event.target as HTMLElement).closest('button, select, summary')) {
        event.preventDefault()
        event.stopPropagation()
      }
    }}>
    <div className="sp-top">
      <div className="sp-title"><Icon name="film" size={18}/><strong title={initial.title}>{initial.title || '未命名剧本'}</strong></div>
      <div className="sp-tabs" role="group" aria-label="剧本视图">
        {(Object.keys(modes) as Mode[]).map(key =>
          <button type="button" key={key} aria-pressed={key === mode} onClick={() => changeMode(key)}>{modes[key]}</button>)}
      </div>
      <div className="sp-top-actions">
        <button type="button" aria-label="导入 Fountain" title="导入 Fountain" disabled={busy}
          onClick={() => { setConfirm(null); setDialog('import') }}><Icon name="filePlus"/><span>导入</span></button>
        <button type="button" aria-label="导出 Fountain" title="导出 Fountain"
          onClick={() => { setConfirm(null); setDialog('export') }}><Icon name="download"/><span>导出</span></button>
        <button type="button" className="sp-primary" aria-label="保存剧本" title="保存剧本  Ctrl+S"
          disabled={savingBlocked || !guard.dirty} onClick={() => void save()}><Icon name="saved"/>保存剧本</button>
        {onClose && <Tool title="关闭剧本" icon="close" disabled={busy} action={close}/>}
      </div>
    </div>
    {editMode && <div className="sp-commands">
      <button type="button" className="sp-side-toggle" aria-pressed={side === 'scenes'}
        onClick={() => setSide(side === 'scenes' ? null : 'scenes')}><Icon name="startPanel"/>场次</button>
      <select aria-label="元素类型" title="切换类型  Tab / Shift+Tab" ref={toolbar}
        value={active.kind} disabled={readOnly}
        onChange={event => draft.structural({ type: 'kind', kind: event.currentTarget.value as Kind })}>
        {kinds.map(kind => <option value={kind} key={kind}>{kindLabels[kind]}</option>)}
      </select>
      <select aria-label="插入元素" title="在当前段后插入" value="" disabled={readOnly}
        onChange={event => draft.structural({ type: 'insert', kind: event.currentTarget.value as Kind })}>
        <option value="" disabled>＋ 插入</option>
        {kinds.map(kind => <option value={kind} key={kind}>{kindLabels[kind]}</option>)}
      </select>
      <i/>
      <Tool title="撤销" icon="undo" disabled={!history.canUndo} action={() => draft.step('undo')}/>
      <Tool title="重做" icon="redo" disabled={!history.canRedo} action={() => draft.step('redo')}/>
      {active.kind !== 'scene_heading' && <>
        <i/>
        <Tool title="上移段落" icon="up" disabled={readOnly || !index} action={() => draft.structural({ type: 'move', direction: -1 })}/>
        <Tool title="下移段落" icon="down" disabled={readOnly || index === frame.lines.length - 1} action={() => draft.structural({ type: 'move', direction: 1 })}/>
      </>}
      <Tool title="删除段落" icon="trash" disabled={readOnly || frame.lines.length < 2} action={() => setConfirm(active)}/>
      <small className="sp-hint">Enter 换段　Tab 切换类型　Shift + Enter 换行</small>
      <button type="button" className="sp-side-toggle" aria-pressed={side === 'details'}
        onClick={() => setSide(side === 'details' ? null : 'details')}><Icon name="endPanel"/>属性</button>
    </div>}
    {switched && <p role="alert" className="sp-alert">宿主已切换作品。当前剧本仍保留在此，已暂停写入，请返回原作品。</p>}
    {draft.failure && <p role="alert" className="sp-alert">{draft.failure}</p>}
    {confirm && <div className="sp-confirm" role="group" aria-label="操作确认">
      {confirm === 'remove' ? <>
        <span>删除第 {index + 1} 段？</span>
        <button type="button" disabled={readOnly} onClick={() => {
          draft.structural({ type: 'remove' })
          setConfirm(null)
        }}>确认删除</button>
      </> : confirm === 'discard' ? <>
        <span>{guard.pending ? '磁盘上的结果尚未核实。关闭会丢弃本地改动，也不会撤销可能已提交的内容。'
          : '关闭后无法找回未保存的改动。'}</span>
        <button type="button" disabled={busy || guard.composing} onClick={()=>void finishClose()}>确认放弃并关闭</button>
      </> : <>
        <span>{guard.pending ? '上一次保存结果还不确定，请先核对。' : '剧本有未保存改动。'}</span>
        <button type="button" disabled={savingBlocked} onClick={async () => {
          const intent = ++closeToken.current
          if (await save() && closeToken.current === intent) await finishClose()
        }}>保存并关闭</button>
        <button type="button" disabled={busy} onClick={() => setConfirm('discard')}>放弃本次改动</button>
      </>}
      <button type="button" onClick={() => setConfirm(null)}>取消</button>
    </div>}
    {editMode ? <div className="sp-desk" data-side={side || ''}>
      <SceneNavigator lines={frame.lines} index={scenes} activeKey={active.key} onJump={jump}
        onReorder={draft.reorder} disabled={false}/>
      <ScriptBody lines={frame.lines} scenes={scenes} activeIndex={index} focus={draft.focus} composing={composing}
        onSelect={draft.select} onInput={draft.input} onJump={jump} onEdit={draft.structural}/>
      <ElementInspector line={active} characters={characters} onChange={draft.changeDetails} disabled={false}>
        {!switched && references && active.kind === 'scene_heading' &&
          <SceneReferences source={initial} revision={guard.revision} references={references}
            line={active} blocked={busy || guard.composing || guard.dirty || guard.pending}/>}
      </ElementInspector>
    </div> : <div className="sp-proof-wrap">
      <ScriptProof lines={frame.lines} title={initial.title} mode={mode} onJump={jump}/>
    </div>}
    <div className="sp-status">
      <span className="sp-doc-status" data-dirty={guard.dirty} role="status">{status}</span>
      <span>修订 {guard.revision}</span>
      <span role="status" className="sp-notice">{guard.composing ? '正在输入…' : draft.message !== status && draft.message || draft.checkpoint}</span>
      <span>{readOnly ? '只读引用　' : ''}{kindLabels[active.kind]}　{index + 1} / {frame.lines.length} 段</span>
    </div>
    {dialog && <ScriptExchange mode={dialog} files={switched ? undefined : files} lines={frame.lines} newKey={newKey}
      onBusy={setFileBusy} onClose={() => setDialog(null)} onAppend={lines => {
        draft.append(lines)
        setMode('edit')
        setSide(null)
        setDialog(null)
      }}/>}
  </section>
}
