import { useLayoutEffect, useRef, type RefObject } from 'react'
import './manuscript.css'
import {difference,mapOffset} from './linkedViews/history'
export interface ManuscriptControl {
 ownsComposition:(area:HTMLTextAreaElement)=>boolean
 activate:(area:HTMLTextAreaElement)=>boolean
 beforeInput:(area:HTMLTextAreaElement,kind:string)=>boolean
 change:(area:HTMLTextAreaElement,text:string,kind?:string)=>void
 key:(area:HTMLTextAreaElement,event:{code:string;ctrlKey:boolean;metaKey:boolean;altKey:boolean;shiftKey:boolean;isComposing:boolean})=>boolean
}

type Cursor = { line: number; column: number; selected: number }
type ManuscriptProps = {
  id: string
  view: number
  value: string
  onChange: (text: string) => void
  onComposition: (active: boolean) => void
  onCursor: (cursor: Cursor) => void
  field: RefObject<HTMLTextAreaElement | null>
  fontSize: number
  layoutKey?: string
  label?:string
  control?:ManuscriptControl
}

export type Viewport = {
  start: number
  end: number
  direction: 'forward' | 'backward' | 'none'
  top: number
  width: number
  fontSize: string
  fontFamily: string
  lineHeight: number
  fullPunctuation?: boolean
  anchor?: { offset: number; inset: number }
}

// Each panel retains its own positions across remounts. Never cache draft text.
const positions = new WeakMap<ManuscriptProps['field'], Map<string, Viewport>>()

// A search can visit the same chapter twice. Its return point is independent
// of the pane's live position, which follows the newly selected hit.
export function captureViewport(area: HTMLTextAreaElement, last?: Viewport): Viewport {
  const style = last ?? getComputedStyle(area)
  return {
    start: area.selectionStart, end: area.selectionEnd, direction: area.selectionDirection,
    top: area.scrollTop, width: area.clientWidth, fontFamily: style.fontFamily,
    fullPunctuation: 'getPropertyValue' in style
      ? style.getPropertyValue('text-spacing-trim') === 'space-all' : style.fullPunctuation,
    fontSize: style.fontSize, lineHeight: typeof style.lineHeight === 'number' ? style.lineHeight : parseFloat(style.lineHeight),
  }
}

export function restoreViewport(area: HTMLTextAreaElement, saved: Viewport | null, previousHeight?: number) {
  const ruler = area.parentElement?.querySelector<HTMLDivElement>('.prose.mirror')
  const resume = previousHeight ? { from: previousHeight, to: area.clientHeight } : undefined
  const view = ruler && saved ? reflow(ruler, area.value, saved, area.clientWidth, resume) : saved
  area.setSelectionRange(view?.start ?? 0, view?.end ?? 0, view?.direction)
  area.scrollTop = view?.top ?? 0
  area.dispatchEvent(new Event('select', { bubbles: true }))
}

// DOM ranges use UTF-16 offsets. Count supplementary Chinese characters once,
// without allocating an array the size of a long selection.
function countCharacters(text: string, start: number, end: number) {
  let count = 0
  for (let i = start; i < end; i++) {
    if (text.codePointAt(i)! > 0xffff) i++
    count++
  }
  return count
}

export function cursorOf(area: HTMLTextAreaElement): Cursor {
  const { value, selectionStart: start, selectionEnd: end, selectionDirection } = area
  const caret = selectionDirection === 'backward' ? start : end
  let line = 1
  let from = 0
  for (let next = value.indexOf('\n'); next >= 0 && next < caret; next = value.indexOf('\n', from)) {
    line++
    from = next + 1
  }
  return {
    line,
    column: countCharacters(value, from, caret) + 1,
    selected: countCharacters(value, start, end),
  }
}

// Measure only on reflow. Keep one character anchored through successive
// splitter movements so rounding to each new line start doesn't drift upwards.
function reflow(ruler: HTMLDivElement, text: string, view: Viewport, width: number, resume?: { from: number; to: number }) {
  const style = getComputedStyle(ruler)
  const line = parseFloat(style.lineHeight)
  const fullPunctuation = style.getPropertyValue('text-spacing-trim') === 'space-all'
  const result = { ...view, width, lineHeight: line, fontSize: style.fontSize, fontFamily: style.fontFamily, fullPunctuation }
  const same = view.width === width && view.lineHeight === line && view.fontSize === result.fontSize &&
    view.fontFamily === result.fontFamily && !!view.fullPunctuation === fullPunctuation
  if (!text || (!view.top && !resume) || (same && (!resume || resume.to >= resume.from))) return result
  const node = document.createTextNode(text + '\u200b')
  ruler.replaceChildren(node)
  const range = document.createRange()
  const charTop = (offset: number) => {
    offset = Math.min(offset, text.length)
    range.setStart(node, offset)
    range.setEnd(node, offset + 1)
    return range.getBoundingClientRect().top
  }
  let caretWasVisible = false
  // Even a cached first-line anchor needs a fresh caret measurement on
  // successive resizes. The author may have scrolled away in between.
  if (!result.anchor || resume) {
    ruler.style.width = view.width + 'px'
    ruler.style.fontFamily = view.fontFamily
    ruler.style.fontSize = view.fontSize
    ruler.style.lineHeight = view.lineHeight + 'px'
    // Marks saved before full-width CJK punctuation used the engine default.
    // First recover the old visible line, even at an unchanged window size.
    ruler.style.setProperty('text-spacing-trim', view.fullPunctuation ? 'space-all' : 'initial')
    const first = charTop(0)
    if (resume) {
      const y = charTop(view.start) - first - view.top
      caretWasVisible = y + view.lineHeight > 0 && y < resume.from
    }
    if (!result.anchor) {
      const target = Math.floor(view.top / view.lineHeight)
      let low = 0
      let high = text.length
      while (low < high) {
        const mid = Math.floor((low + high) / 2)
        if (Math.round((charTop(mid) - first) / view.lineHeight) < target) low = mid + 1
        else high = mid
      }
      result.anchor = { offset: low, inset: view.top % view.lineHeight }
    }
  }
  ruler.style.fontFamily = ''
  ruler.style.fontSize = ''
  ruler.style.lineHeight = ''
  ruler.style.removeProperty('text-spacing-trim')
  ruler.style.width = width + 'px'
  const origin = charTop(0)
  result.top = Math.round((charTop(result.anchor.offset) - origin) / line) * line + result.anchor.inset
  // A smaller window may no longer fit both the old first line and the
  // insertion point. Respect an author who deliberately scrolled away.
  if (resume && caretWasVisible) {
    const y = charTop(view.start) - origin
    if (y < result.top || y + line > result.top + resume.to) result.top = Math.max(0, y - (resume.to - line) / 2)
  }
  ruler.replaceChildren()
  return result
}

export function Manuscript({ id, view, value, onChange, onComposition, onCursor, field, fontSize, layoutKey, label='正文', control }: ManuscriptProps) {
  const mirror = useRef<HTMLDivElement>(null)
  const remeasure = useRef<(() => void) | null>(null)
  // A ref can be reattached to the same textarea while the IME still owns it.
  const composing = useRef<HTMLTextAreaElement | null>(null)
  const callbacks = useRef({ onCursor, onComposition, control })
  const previousValue=useRef(value)
  function syncComposition(){const owner=composing.current;if(owner&&callbacks.current.control&&!callbacks.current.control.ownsComposition(owner))composing.current=null}
  useLayoutEffect(() => {
    callbacks.current = { onCursor, onComposition, control }
  }, [onCursor, onComposition, control])

  useLayoutEffect(() => {
    const area = field.current!
    const ruler = mirror.current!
    const views = positions.get(field) ?? new Map<string, Viewport>()
    positions.set(field, views)
    if (composing.current !== area) composing.current = null
    let cursor: Cursor | undefined
    let height = area.clientHeight

    function reportCursor() {
      const next = cursorOf(area)
      if (cursor && cursor.line === next.line && cursor.column === next.column && cursor.selected === next.selected) return
      cursor = next
      callbacks.current.onCursor(next)
    }
    function remember(event?: Event) {
      syncComposition()
      // The input handler below runs before React's delegated onChange. Publishing
      // cursor state here would re-render the textarea with its previous value.
      if (!composing.current && event && event.type !== 'scroll' && event.type !== 'input') reportCursor()
      const width = area.clientWidth
      const last = views.get(id)
      // The browser may scroll to clamp the old offset before ResizeObserver runs.
      if (!width || (last && width !== last.width)) return
      views.set(id, {
        ...captureViewport(area, last),
        anchor: event?.type !== 'input' && last?.top === area.scrollTop ? last.anchor : undefined,
      })
    }
    function resize(reason: 'mount' | 'style' | 'resize' = 'resize') {
      syncComposition()
      const width = area.clientWidth
      const nextHeight = area.clientHeight
      if (!width || !nextHeight || composing.current) return
      const last = views.get(id)
      if (last) {
        if (reason === 'resize' && width === last.width && height === nextHeight && last.fontSize === getComputedStyle(area).fontSize) return
        const caret = height && last.start === last.end && last.start > 0
          ? { from: height, to: nextHeight } : undefined
        // A font change can commit before a queued scroll event. Use the
        // author's live offset with the previous metrics, unless the browser
        // merely clamped it to the shorter document. A remount starts at zero
        // and must always restore the saved position instead.
        const top = area.scrollTop
        const scrolled = reason === 'style' && width === last.width && top !== last.top &&
          !(last.top > top && top + nextHeight >= area.scrollHeight - 1)
        const origin = scrolled ? { ...last, top, anchor: undefined } : last
        const next = reflow(ruler, area.value, origin, width, caret)
        area.scrollTop = next.top
        next.top = area.scrollTop
        views.set(id, next)
      }
      height = nextHeight
      remember()
    }
    function beginComposition() {
      syncComposition()
      if (field.current !== area || composing.current === area) return
      if(callbacks.current.control&&!callbacks.current.control.activate(area))return
      composing.current = area
      callbacks.current.onComposition(true)
    }
    function endComposition() {
      syncComposition()
      if (field.current !== area || composing.current !== area) return
      composing.current = null
      // The writer rereads the live value. A later final input still flows
      // through onChange, without appending the composition data twice.
      callbacks.current.onComposition(false)
      resize()
      reportCursor()
    }

    function beforeInput(event:InputEvent){if(callbacks.current.control&&!callbacks.current.control.beforeInput(area,event.inputType))event.preventDefault()}
    const last = views.get(id)
    if (last) area.setSelectionRange(last.start, last.end, last.direction)
    resize('mount')
    reportCursor()
    remeasure.current = () => resize('style')
    const observer = new ResizeObserver(() => resize())
    observer.observe(area)
    // Blur and raw DOM cleanup only record the viewport. The shared session
    // separately validates any retired IME owner before releasing its guard.
    const events = ['scroll', 'select', 'selectionchange', 'input', 'blur']
    events.forEach(name => area.addEventListener(name, remember))
    area.addEventListener('beforeinput',beforeInput)
    area.addEventListener('compositionstart', beginComposition)
    area.addEventListener('compositionend', endComposition)
    return () => {
      remember()
      remeasure.current = null
      observer.disconnect()
      events.forEach(name => area.removeEventListener(name, remember))
      area.removeEventListener('beforeinput',beforeInput)
      area.removeEventListener('compositionstart', beginComposition)
      area.removeEventListener('compositionend', endComposition)
    }
  }, [field, id])

  useLayoutEffect(()=>{
    syncComposition()
    const area=field.current,prior=previousValue.current;previousValue.current=value
    if(!control||!area||prior===value||document.activeElement===area||composing.current===area)return
    const last=positions.get(field)?.get(id);if(!last)return
    const patch=difference(prior,value)
    area.setSelectionRange(mapOffset(last.start,patch),mapOffset(last.end,patch),last.direction)
    area.scrollTop=last.top
  },[value,control,field,id])

  // Changing the font can rewrap the text without resizing the element.
  useLayoutEffect(() => {
    remeasure.current?.()
  }, [fontSize, layoutKey])

  return <div className="manuscript" lang="zh-CN" style={{ fontSize }}>
    <textarea key={id} ref={field} className="prose" data-document={id} data-view={view} aria-label={label}
      placeholder="开始写作…" spellCheck={false} autoComplete="off"
      value={value} onPointerDownCapture={event=>{if(control&&!control.activate(event.currentTarget))event.preventDefault()}}
      onFocus={event=>{syncComposition();control?.activate(event.currentTarget)}}
      onKeyDownCapture={event=>{if(control?.key(event.currentTarget,event.nativeEvent)){event.preventDefault();event.stopPropagation()}}}
      onChange={event => {
        if (field.current === event.currentTarget){if(control)control.change(event.currentTarget,event.currentTarget.value,(event.nativeEvent as InputEvent).inputType);else onChange(event.currentTarget.value)}
      }} />
    <div ref={mirror} className="prose mirror" aria-hidden="true" />
  </div>
}
