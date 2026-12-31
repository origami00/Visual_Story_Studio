import { useId, useLayoutEffect, useRef, useState, type RefObject } from 'react'
import { reviewSpanLimit, type AdoptionEdit } from './adoptionEdit'
import { editorText, inputRange, pasteEditorText, type EditorRange } from './lineEndings'
import { ManuscriptEdits } from './manuscriptEdits'

interface Props {
  field: RefObject<HTMLTextAreaElement | null>
  hidden: boolean
  edit: AdoptionEdit
  draft: string
  issue?: string
  change: (raw: string) => void
}

// Keep the exact raw line breaks of both starting points. The browser
// exposes only LF offsets, including when undoing a textarea edit.
export function RewriteInput({ field, hidden, edit, draft, issue, change }: Props) {
  const id = useId()
  const hint = useId()
  const history = useRef(new ManuscriptEdits())
  const selection = useRef<(EditorRange & { kind: string }) | undefined>(undefined)
  const pasted = useRef<string | undefined>(undefined)
  const [refused, setRefused] = useState(false)
  const held = useRef('')
  useLayoutEffect(() => {
    const el = field.current!
    const remember = (event: InputEvent) => {
      selection.current = { start: el.selectionStart, end: el.selectionEnd, kind: event.inputType }
    }
    el.addEventListener('beforeinput', remember)
    return () => el.removeEventListener('beforeinput', remember)
  }, [field])
  function useText(raw: string) {
    history.current = new ManuscriptEdits()
    selection.current = undefined
    setRefused(false)
    change(raw)
    const el = field.current!
    el.value = editorText(raw)
    el.focus()
    el.select()
  }
  return <div className="rewrite-input" hidden={hidden}>
    <div className="rewrite-controls">
      <label htmlFor={id}>改写内容</label>
      <small title="按 UTF-16 代码单元计数。换行 CRLF 和部分生僻字各占两个单位。">{draft.length} / {reviewSpanLimit}</small>
      <button type="button" onClick={() => useText(edit.removed)}>用原文</button>
      <button type="button" onClick={() => useText(edit.inserted)}>用外部稿</button>
    </div>
    <textarea ref={field} id={id} rows={3} value={editorText(draft)}
      placeholder="在这里写下自己的版本" spellCheck={false} autoComplete="off"
      aria-invalid={!!issue} aria-describedby={hint}
      onKeyDown={event => {
        // Enter/Space held on a button must not replace the draft when
        // focus moves here. Repeating a key pressed here still types.
        if (event.nativeEvent.isComposing || event.keyCode === 229 ||
            (event.key !== 'Enter' && event.key !== ' ')) return
        if (!event.repeat) held.current = event.key
        else if (held.current !== event.key) event.preventDefault()
      }}
      onKeyUp={event => { if (held.current === event.key) held.current = '' }}
      onBlur={() => { held.current = ''; pasted.current = undefined; selection.current = undefined }}
      onPaste={event => {
        pasted.current = undefined
        const incoming = event.clipboardData.getData('text/plain')
        if (!incoming) return
        // Refuse an oversized clipboard in full, rather than silently
        // truncating at maxLength or mounting a whole book in the input.
        if (incoming.length > reviewSpanLimit) {
          event.preventDefault()
          setRefused(true)
          return
        }
        const el = event.currentTarget
        pasted.current = pasteEditorText(draft, el.selectionStart, el.selectionEnd, incoming)
      }}
      onInput={event => {
        // onChange skips a CRLF ↔ LF replacement with the same visible value.
        const { value, selectionStart, selectionEnd } = event.currentTarget
        const kind = (event.nativeEvent as InputEvent).inputType
        const range = selection.current?.kind === kind ? inputRange(editorText(draft), value, kind,
          selection.current, { start: selectionStart, end: selectionEnd }) : undefined
        change(history.current.apply(draft, value, range, kind, pasted.current))
        setRefused(false)
        selection.current = undefined
        pasted.current = undefined
      }}/>
    <p id={hint} role="status" className={issue || refused ? 'rewrite-issue' : undefined}>
      {refused ? '粘贴内容过长，未粘贴。' + (issue || '可继续使用框内文字。')
        : issue || '只改标记处。按 Enter 换行，预览后再确认。取消会放弃本次改写。'}
    </p>
  </div>
}
