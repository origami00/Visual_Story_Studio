import { memo, useCallback, useLayoutEffect, useMemo, useRef, type ChangeEvent, type KeyboardEvent } from 'react'
import { editorText } from '../lineEndings'
import type { Edit, Selection } from './edit'
import { dialogueLabels, headingText, isDialogue, kindLabels, speakerText, type Element, type Elements } from './model'
import type { SceneRange } from './scenes'

interface RowProps {
  line: Element
  index: number
  number?: string
  active: boolean
  onChange: (event: ChangeEvent<HTMLTextAreaElement>) => void
}

function annotation(line: Element) {
  if (line.kind === 'scene_heading') return headingText({ ...line, text: '' })
  if (!isDialogue(line.kind)) return ''
  const s = line.speech
  return [speakerText(line), s?.dialogueType && s.dialogueType !== 'normal' &&
    dialogueLabels[s.dialogueType], s?.delivery, s?.parenthetical && '（' + s.parenthetical + '）']
    .filter(Boolean).join(' · ')
}

const Paragraph = memo(function Paragraph({ line, index, number, active, onChange }: RowProps) {
  const area = useRef<HTMLTextAreaElement>(null)
  const note = annotation(line)
  const label = kindLabels[line.kind]
  const value = editorText(line.text)
  useLayoutEffect(() => {
    const field = area.current!
    if (CSS.supports('field-sizing', 'content')) return
    const resize = () => {
      field.style.height = 'auto'
      field.style.height = field.scrollHeight + 'px'
    }
    resize()
    let width = field.clientWidth
    const observer = new ResizeObserver(() => {
      if (width === field.clientWidth) return
      width = field.clientWidth
      resize()
    })
    observer.observe(field)
    return () => observer.disconnect()
  }, [value, line.kind])
  return <div className="sp-paragraph" data-kind={line.kind} data-active={active}>
    <label>
      <span className="sp-kind" aria-hidden="true" title={number ? '第 ' + number + ' 场' : label}>
        {number ? number + ' 场' : label}{line.readOnly && ' · 只读'}
      </span>
      <span className="sp-writing">
        {note && <span className="sp-annotation">{note}</span>}
        <textarea rows={1} ref={area} data-sp-key={line.key} data-sp-index={index}
          aria-label={label + '，第 ' + (index + 1) + ' 段' + (line.readOnly ? '，只读' : '')}
          spellCheck={false} readOnly={!!line.readOnly}
          placeholder={line.kind === 'scene_heading' && note ? '补充场景标题' : label}
          value={value} onChange={onChange} />
      </span>
    </label>
  </div>
})

export function selectionOf(field: HTMLTextAreaElement): Selection {
  return { key: field.dataset.spKey!, start: field.selectionStart, end: field.selectionEnd }
}

interface Props {
  lines: Elements
  scenes: readonly SceneRange[]
  activeIndex: number
  focus: Selection | null
  composing: () => boolean
  onSelect: (selection: Selection) => void
  onInput: (field: HTMLTextAreaElement) => void
  onJump: (key: string, offset?: number) => void
  onEdit: (action: Edit, selection: Selection) => void
}

const pageSize = 96

export function ScriptBody({ lines, scenes, activeIndex, focus, composing, onSelect, onInput, onJump, onEdit }: Props) {
  const body = useRef<HTMLDivElement>(null)
  const handler = useRef(onInput)
  useLayoutEffect(() => { handler.current = onInput }, [onInput])
  const change = useCallback((event: ChangeEvent<HTMLTextAreaElement>) => handler.current(event.currentTarget), [])
  const first = Math.floor(activeIndex / pageSize) * pageSize
  const limit = Math.min(lines.length, first + pageSize)
  const numbers = useMemo(() => new Map(scenes.map(s => [s.key, s.number])), [scenes])
  useLayoutEffect(() => {
    if (!focus || composing()) return
    const fields = body.current!.querySelectorAll<HTMLTextAreaElement>('textarea[data-sp-key]')
    const field = Array.from(fields).find(el => el.dataset.spKey === focus.key)
    if (!field) return
    field.focus({ preventScroll: true })
    field.setSelectionRange(focus.start, focus.end)
    field.scrollIntoView({ block: 'nearest' })
  }, [focus, composing])

  function select(target: EventTarget) {
    if (target instanceof HTMLTextAreaElement && target === document.activeElement && !composing())
      onSelect(selectionOf(target))
  }

  function key(event: KeyboardEvent<HTMLDivElement>) {
    const target = event.target
    if (!(target instanceof HTMLTextAreaElement) || composing() || event.nativeEvent.isComposing ||
        event.nativeEvent.keyCode === 229 || event.ctrlKey || event.metaKey) return
    const selection = selectionOf(target)
    const start = selection.start === selection.end && selection.start === 0
    const end = selection.start === selection.end && selection.end === target.value.length
    const index = Number(target.dataset.spIndex)
    const up = event.key === 'ArrowUp', down = event.key === 'ArrowDown'
    if (!event.shiftKey && ((up && (event.altKey || start)) || (down && (event.altKey || end)))) {
      const next = lines[index + (up ? -1 : 1)]
      if (!next) return
      event.preventDefault()
      onJump(next.key, up ? editorText(next.text).length : 0)
      return
    }
    if (event.altKey || target.readOnly) return
    const action: Edit | undefined = event.key === 'Enter' && !event.shiftKey ? { type: 'enter' }
      : event.key === 'Tab' ? { type: 'cycle', reverse: event.shiftKey }
      : event.key === 'Backspace' && start && !event.shiftKey ? { type: 'backspace' }
      : event.key === 'Delete' && end && !event.shiftKey ? { type: 'delete' } : undefined
    if (!action) return
    event.preventDefault()
    if (!event.repeat) onEdit(action, selection)
  }

  return <div className="sp-paper-well" ref={body} onKeyDown={key}
    onFocus={event => select(event.target)} onSelect={event => select(event.target)}
    onBlur={event => {
      // A toolbar click can move focus before React publishes the final
      // selectionchange. Read the old textarea directly while it still exists.
      const field = event.target
      if (field instanceof HTMLTextAreaElement && field.isConnected &&
          field.dataset.spKey === lines[activeIndex].key && !composing()) onSelect(selectionOf(field))
    }}>
    <div className="sp-page">
      {first > 0 && <button type="button" className="sp-pager"
        onClick={() => onJump(lines[first - 1].key)}>上一段 · {first}</button>}
      {lines.slice(first, limit).map((line, i) => <Paragraph key={line.key}
        line={line} index={first + i} active={first + i === activeIndex} number={numbers.get(line.key)} onChange={change}/>)}
      {limit < lines.length && <button type="button" className="sp-pager"
        onClick={() => onJump(lines[limit].key)}>下一段 · {limit + 1}</button>}
    </div>
  </div>
}
