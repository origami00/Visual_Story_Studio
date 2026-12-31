import { useId, useLayoutEffect, useRef, type RefObject } from 'react'
import { reviewSpanLimit, type AdoptionEdit } from './adoptionEdit'
import { editorText, pasteEditorText, type EditorRange } from './lineEndings'
import { ManuscriptEdits } from './manuscriptEdits'

interface Props {
  field: RefObject<HTMLTextAreaElement | null>
  hidden: boolean
  edit: AdoptionEdit
  draft: string
  issue?: string
  change: (raw: string) => void
  reject: (message: string) => void
}

// Keep the exact raw line breaks of both starting points. The browser
// exposes only LF offsets, including when undoing a textarea edit.
export function RewriteInput({ field, hidden, edit, draft, issue, change, reject }: Props) {
  const id = useId()
  const hint = useId()
  const history = useRef(new ManuscriptEdits())
  const selection = useRef<EditorRange | undefined>(undefined)
  const pasted = useRef<string | undefined>(undefined)
  const held = useRef('')
  useLayoutEffect(() => {
    const el = field.current!
    const remember = () => { selection.current = { start: el.selectionStart, end: el.selectionEnd } }
    el.addEventListener('beforeinput', remember)
    return () => el.removeEventListener('beforeinput', remember)
  }, [field])
  function useText(raw: string) {
    history.current = new ManuscriptEdits()
    selection.current = undefined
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
      onBlur={() => { held.current = ''; pasted.current = undefined }}
      onPaste={event => {
        pasted.current = undefined
        const incoming = event.clipboardData.getData('text/plain')
        if (!incoming) return
        // Refuse an oversized clipboard in full, rather than silently
        // truncating at maxLength or mounting a whole book in the input.
        if (incoming.length > reviewSpanLimit) {
          event.preventDefault()
          reject('粘贴内容过长，未粘贴。请缩短后重试。')
          return
        }
        const el = event.currentTarget
        pasted.current = pasteEditorText(draft, el.selectionStart, el.selectionEnd, incoming)
      }}
      onInput={event => {
        // onChange skips a CRLF ↔ LF replacement with the same visible value.
        change(history.current.apply(draft, event.currentTarget.value, selection.current,
          (event.nativeEvent as InputEvent).inputType, pasted.current))
        selection.current = undefined
        pasted.current = undefined
      }}/>
    <p id={hint} role="status" className={issue ? 'rewrite-issue' : undefined}>
      {issue || '只改标记处。按 Enter 换行，预览后再确认。取消会放弃本次改写。'}
    </p>
  </div>
}
