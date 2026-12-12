import { useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from 'react'
import { Icon } from './Icons'
import './find.css'

type FindBarProps = {
  field: RefObject<HTMLTextAreaElement | null>
  onClose: () => void
  docId: string
  value: string
}

// A textarea hides its selection when the search input has focus. Reuse the
// manuscript's wrapping rules and retain just the hit rectangles after layout.
function reveal(area: HTMLTextAreaElement, start: number, end: number) {
  area.setSelectionRange(start, end)
  const mirror = area.parentElement?.querySelector<HTMLDivElement>('.prose.mirror')
  if (!mirror) return
  const layer = document.createElement('div')
  layer.className = 'find-highlight'
  layer.setAttribute('aria-hidden', 'true')
  mirror.after(layer)

  function scroll() {
    layer.style.transform = `translateY(${-area.scrollTop}px)`
  }
  let layout = ''
  const draw = () => {
    const width = area.clientWidth
    const key = width + '/' + getComputedStyle(area).fontSize
    if (!width || key === layout) return
    layout = key
    mirror.style.width = width + 'px'
    // Include the rest of the paragraph so punctuation and words wrap correctly.
    const text = area.value
    const newline = text.indexOf('\n', end)
    const node = document.createTextNode(newline < 0 ? text : text.slice(0, newline))
    mirror.replaceChildren(node)
    const range = document.createRange()
    range.setStart(node, start)
    range.setEnd(node, end)
    const origin = mirror.getBoundingClientRect()
    const boxes = Array.from(range.getClientRects())
    mirror.replaceChildren()
    layer.replaceChildren(...boxes.map(box => {
      const rect = document.createElement('span')
      Object.assign(rect.style, {
        left: box.left - origin.left + 'px', top: box.top - origin.top + 'px',
        width: box.width + 'px', height: box.height + 'px',
      })
      return rect
    }))
    if (!boxes.length) return
    const top = boxes[0].top - origin.top
    const bottom = boxes[boxes.length - 1].bottom - origin.top
    const height = area.clientHeight
    if (top < area.scrollTop || bottom > area.scrollTop + height) {
      area.scrollTop = top - Math.max(0, (height - (bottom - top)) / 2)
    }
    scroll()
  }
  draw()
  const observer = new ResizeObserver(draw)
  observer.observe(area)
  observer.observe(mirror)
  area.addEventListener('scroll', scroll)
  return () => {
    area.removeEventListener('scroll', scroll)
    observer.disconnect()
    layer.remove()
  }
}

export function FindBar({ field, onClose, docId, value }: FindBarProps) {
  const input = useRef<HTMLInputElement>(null)
  const composing = useRef(false)
  const [search, setSearch] = useState({ docId, term: '', from: 0 })
  const term = search.docId === docId ? search.term : ''
  const matches = useMemo(() => {
    const offsets: number[] = []
    if (term) {
      for (let i = value.indexOf(term); i >= 0; i = value.indexOf(term, i + term.length)) offsets.push(i)
    }
    return offsets
  }, [term, value])
  const index = Math.max(0, matches.findIndex(offset => offset >= search.from))
  const start = matches[index]

  useEffect(() => {
    const area = field.current
    const box = input.current!
    const from = area?.selectionStart ?? 0
    box.value = area?.value.slice(from, area.selectionEnd).split('\n', 1)[0] ?? ''
    composing.current = false
    setSearch({ docId, term: box.value, from })
    box.focus()
    box.select()
  }, [docId, field])

  useLayoutEffect(() => {
    const area = field.current
    // Editing with the bar open must never move the writer's caret or interrupt IME.
    if (!area || area === document.activeElement || start === undefined || area.value !== value) return
    return reveal(area, start, start + term.length)
  }, [field, search, start, term, value])

  function move(step: number) {
    if (!matches.length || composing.current) return
    const from = matches[(index + step + matches.length) % matches.length]
    setSearch({ docId, term, from })
    input.current?.focus()
  }

  function close() {
    onClose()
    field.current?.focus({ preventScroll: true })
  }

  return <div className="find-bar" role="search" aria-label="正文查找" onKeyDown={event => {
    if (composing.current || event.nativeEvent.isComposing || event.keyCode === 229) {
      event.stopPropagation()
      return
    }
    if (event.key === 'Escape') {
      event.preventDefault()
      event.stopPropagation()
      close()
    } else if (event.key === 'Enter' && event.target === input.current) {
      event.preventDefault()
      event.stopPropagation()
      move(event.shiftKey ? -1 : 1)
    }
  }}>
    <label>
      <Icon name="search" size={14} />
      <input ref={input} aria-label="查找正文" placeholder="查找正文" autoComplete="off" spellCheck={false}
        onCompositionStart={() => { composing.current = true }}
        onCompositionEnd={event => {
          composing.current = false
          setSearch({ docId, term: event.currentTarget.value, from: 0 })
        }}
        onChange={event => {
          if (!composing.current) setSearch({ docId, term: event.currentTarget.value, from: 0 })
        }} />
    </label>
    <span role="status" className={term && !matches.length ? 'find-empty' : ''}>
      {term && (matches.length ? `${index + 1} / ${matches.length}` : '无结果')}
    </span>
    <button type="button" aria-label="上一个" title="上一个 (Shift+Enter)"
      disabled={!matches.length} onClick={() => move(-1)}><Icon name="up" /></button>
    <button type="button" aria-label="下一个" title="下一个 (Enter)"
      disabled={!matches.length} onClick={() => move(1)}><Icon name="down" /></button>
    <button type="button" aria-label="关闭查找" title="关闭查找 (Esc)"
      onClick={close}><Icon name="close" size={15} /></button>
  </div>
}
