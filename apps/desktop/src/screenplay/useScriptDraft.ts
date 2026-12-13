import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { caret, DraftHistory, typeIn, updateLine, type Frame } from './draft'
import { edit, type Edit, type Selection } from './edit'
import type { Element, Elements } from './model'
import { ScriptSession, ScriptSessionError } from './session'

export interface ScriptGuard {
  dirty: boolean
  busy: boolean
  pending: boolean
  composing: boolean
  revision: number
}

export function newKey() { return crypto.randomUUID() }

export function useScriptDraft(session: ScriptSession, original: Elements, initial?: Selection, focusInitial = false) {
  const [history] = useState(() => new DraftHistory(original.length))
  const [frame, setFrame] = useState<Frame>(() => ({
    lines: structuredClone(original), selection: initial ?? caret(original[0].key),
  }))
  const current = useRef(frame)
  const [focus, setFocus] = useState<Selection | null>(focusInitial && initial ? initial : null)
  const [message, notify] = useState('')
  const [failure, setFailure] = useState('')
  const [saving, setSaving] = useState(false)
  const [ime, setIme] = useState(false)
  const composingField = useRef<EventTarget | null>(null)
  const beforeComposition = useRef<Frame | null>(null)
  const composing = useCallback(() => composingField.current !== null, [])
  const alive = useRef(false)
  useLayoutEffect(() => {
    alive.current = true
    return () => { alive.current = false }
  }, [])

  function display(next: Frame, focusBody: boolean) {
    current.current = next
    setFrame(next)
    if (focusBody) setFocus({ ...next.selection })
  }

  function apply(next: Frame, field?: string) {
    if (next.lines === current.current.lines) return
    if (!composing()) history.push(current.current, next, field)
    display(next, !field)
    notify('')
  }

  function select(selection: Selection) {
    const previous = current.current
    if (previous.selection.key !== selection.key) {
      if (!previous.lines.some(line => line.key === selection.key)) return
      history.separate()
      display({ ...previous, selection }, false)
    } else {
      // Caret changes within a row do not invalidate the outline and inspector.
      current.current = { ...previous, selection }
    }
  }
  function jump(key: string, offset = 0) {
    const lines = current.current.lines
    if (composing() || !lines.some(line => line.key === key)) return
    history.separate()
    display({ lines, selection: caret(key, offset) }, true)
  }
  function restoreFocus() {
    display(current.current, true)
  }
  function input(field: HTMLTextAreaElement) {
    const { selectionStart: start, selectionEnd: end } = field
    const key = field.dataset.spKey
    const line = current.current.lines[Number(field.dataset.spIndex)]
    if (!key || line?.key !== key || line.readOnly) return
    const changed = typeIn(line, field.value)
    apply(updateLine(current.current, changed, { key, start, end }), 'text/' + key)
  }

  function changeDetails(next: Element) {
    if (next.key !== current.current.selection.key) return
    const control = document.activeElement
    const field = control?.closest('label')?.firstChild?.textContent || 'meta'
    apply(updateLine(current.current, next), 'details/' + next.key + '/' + field)
    if (!(control instanceof HTMLInputElement || control instanceof HTMLTextAreaElement)) history.separate()
  }

  function structural(action: Edit, selection = current.current.selection) {
    if (composing()) return
    const result = edit(current.current.lines, selection, action, newKey, key => session.isKnownSource(key))
    if (result) {
      current.current = { ...current.current, selection }
      apply(result)
    } else if (action.type === 'kind' || action.type === 'cycle') {
      notify('请先检查场景属性或人物信息，切换类型会丢失现有字段。')
    } else if (action.type === 'move' || action.type === 'remove') {
      notify('请保留场景标题、只读引用以及至少一个可编辑段落。')
    } else if (action.type === 'backspace' || action.type === 'delete') {
      notify('相邻段落的类型、人物或权限不同，未合并。')
    } else notify('当前选区无法安全拆分，请调整光标位置。')
  }

  function step(direction: 'undo' | 'redo') {
    if (composing()) return
    const next = history.step(current.current, direction)
    if (next) {
      display(next, true)
      notify('')
    }
  }
  function reorder(lines: Elements, activeKey: string) {
    if (composing()) return
    const selection = current.current.selection
    apply({ lines, selection: selection.key === activeKey ? selection : caret(activeKey) })
  }
  function append(lines: Elements) {
    if (composing() || !lines.length) return
    apply({ lines: [...current.current.lines, ...lines], selection: caret(lines[0].key) })
  }

  function startComposition(target: EventTarget) {
    if (composingField.current) return
    composingField.current = target
    beforeComposition.current = current.current
    history.separate()
    setIme(true)
  }
  function endComposition(target: EventTarget) {
    if (target !== composingField.current) return
    if (target instanceof HTMLTextAreaElement && target.dataset.spKey) input(target)
    const before = beforeComposition.current
    beforeComposition.current = null
    // The IME may pause on a candidate longer than a typing undo group. Do
    // not leave intermediate spellings in undo, including cancelled input.
    if (before && before.lines !== current.current.lines) {
      const after = current.current
      const i = before.lines.findIndex(line => line.key === before.selection.key)
      if (i >= 0 && JSON.stringify(before.lines[i]) === JSON.stringify(after.lines[i]))
        display({ ...before, selection: after.selection }, false)
      else history.push(before, after)
    }
    composingField.current = null
    setIme(false)
    history.separate()
  }

  const save = useCallback(async () => {
    if (composing() || session.busy) return false
    history.separate()
    const submitted = current.current.lines
    setSaving(true)
    setFailure('')
    notify('')
    try {
      await session.save(submitted)
      const clean = !session.isDirty(current.current.lines)
      if (alive.current) notify(clean ? '已保存' : '上一稿已保存，当前仍有改动。')
      return clean && alive.current && !composing() && submitted === current.current.lines
    } catch (error) {
      if (alive.current) setFailure(error instanceof ScriptSessionError
        ? error.message : '暂时无法保存，请保留当前稿件。')
      return false
    } finally {
      if (alive.current) setSaving(false)
    }
  }, [composing, history, session])

  const [checkpoint,reportCheckpoint]=useState('')
  const [checkpointVersion,bumpCheckpoint]=useState(0)
  const touchedDraft=useRef(false)
  useEffect(()=>{
    if(ime||saving||(!session.isDirty(frame.lines)&&!touchedDraft.current))return
    const submitted=frame.lines
    const timer=window.setTimeout(()=>{
      void session.checkpoint(submitted).then(staged=>{
        if(!alive.current||current.current.lines!==submitted)return
        if(staged){bumpCheckpoint(v=>v+1);touchedDraft.current=true;reportCheckpoint(session.isDirty(submitted)?'恢复草稿已暂存':'')}
      },()=>{if(alive.current&&current.current.lines===submitted)reportCheckpoint('恢复草稿未能暂存，请保留输入并重试保存。')})
    },600)
    return()=>window.clearTimeout(timer)
  },[frame.lines,ime,saving,session])
  const dirty = session.isDirty(frame.lines)
  const guard: ScriptGuard = {
    dirty, composing: ime, busy: saving, pending: session.pending, revision: session.revision,
  }

  useEffect(() => {
    function protect(event: BeforeUnloadEvent) {
      if (!composing() && !session.busy && !session.isDirty(current.current.lines)) return
      event.preventDefault()
      event.returnValue = true
    }
    window.addEventListener('beforeunload', protect)
    return () => window.removeEventListener('beforeunload', protect)
  }, [composing, session])

  return { frame, focus, history, guard, failure, message, checkpoint, checkpointVersion, notify, composing,
    input, select, jump, restoreFocus, structural, changeDetails, reorder, append, step, save,
    startComposition, endComposition }
}
