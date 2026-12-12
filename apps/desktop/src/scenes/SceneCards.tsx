import { useLayoutEffect, useMemo, useRef, type KeyboardEvent, type PointerEvent } from 'react'
import { Icon } from '../Icons'
import { cardDrop, cardShortcut } from './cardActions'
import type { SceneBoardData, SceneNode } from './types'
import './cards.css'

type Props = {
  board: SceneBoardData
  scenes: readonly SceneNode[]
  visible: readonly SceneNode[]
  selectedId: string
  view: 'cards' | 'list'
  onSelect: (id: string) => void
  onMove: (id: string, targetId: string, side: 'before' | 'after') => void
  disabled: boolean
  canMove: boolean
}

type Drag = {
  pointer: number
  button: HTMLButtonElement
  source: SceneNode
  startX: number
  startY: number
  x: number
  y: number
  marker?: HTMLElement
  frame?: number
}

// Use pointer capture like the chapter list. A drop belongs to this pane only.
function useCardDrag({ board, visible, view, onMove }: Props, movable: boolean) {
  const list = useRef<HTMLOListElement>(null)
  const drag = useRef<Drag | null>(null)
  const suppressClick = useRef(false)

  function cancel() {
    const d = drag.current
    if (!d) return
    drag.current = null
    suppressClick.current = true
    if (d.frame !== undefined) cancelAnimationFrame(d.frame)
    if (d.marker) delete d.marker.dataset.drop
    delete d.button.dataset.dragging
    if (d.button.hasPointerCapture(d.pointer)) d.button.releasePointerCapture(d.pointer)
  }

  useLayoutEffect(() => {
    function escape(e: globalThis.KeyboardEvent) {
      if (!drag.current || e.key !== 'Escape') return
      e.preventDefault()
      e.stopPropagation()
      cancel()
    }
    window.addEventListener('keydown', escape, true)
    window.addEventListener('blur', cancel)
    return () => {
      window.removeEventListener('keydown', escape, true)
      window.removeEventListener('blur', cancel)
      cancel()
    }
  }, [board.projectId, board.workId, board.templateId, board.snapshot, view, movable])

  function target(d: Drag) {
    const host = list.current
    const item = document.elementFromPoint(d.x, d.y)?.closest<HTMLElement>('[data-scene-index]')
    if (!host || !item || item.parentElement !== host) return null
    const scene = visible[Number(item.dataset.sceneIndex)]
    if (!scene) return null
    const horizontal = view === 'cards' && host.children[1]?.getBoundingClientRect().left >
      host.children[0].getBoundingClientRect().left
    const move = cardDrop(d.source, scene, d, item.getBoundingClientRect(), horizontal)
    return move && { item, horizontal, move }
  }

  function preview(d: Drag) {
    const host = list.current
    if (!host || d !== drag.current) return
    const bounds = host.getBoundingClientRect()
    const edge = Math.min(30, bounds.height / 4)
    const last = host.scrollTop
    if (d.x >= bounds.left && d.x < bounds.right && d.y >= bounds.top && d.y < bounds.bottom) {
      if (d.y < bounds.top + edge) host.scrollTop -= 8
      else if (d.y >= bounds.bottom - edge) host.scrollTop += 8
    }
    const hit = target(d)
    if (d.marker && d.marker !== hit?.item) delete d.marker.dataset.drop
    d.marker = hit?.item
    if (hit) {
      hit.item.dataset.axis = hit.horizontal ? 'x' : 'y'
      hit.item.dataset.drop = hit.move.side
    }
    d.frame = last === host.scrollTop ? undefined : requestAnimationFrame(() => preview(d))
  }

  function begin(e: PointerEvent<HTMLButtonElement>, source: SceneNode) {
    if (!e.isPrimary || e.button !== 0 || drag.current) return
    suppressClick.current = false
    if (!movable) return
    e.currentTarget.setPointerCapture(e.pointerId)
    drag.current = { pointer: e.pointerId, button: e.currentTarget, source,
      startX: e.clientX, startY: e.clientY, x: e.clientX, y: e.clientY }
  }

  function update(e: PointerEvent) {
    const d = drag.current
    if (!d || e.pointerId !== d.pointer) return
    if (!suppressClick.current && Math.max(Math.abs(e.clientX - d.startX), Math.abs(e.clientY - d.startY)) < 5) return
    suppressClick.current = true
    d.button.dataset.dragging = 'true'
    d.x = e.clientX
    d.y = e.clientY
    if (d.frame === undefined) d.frame = requestAnimationFrame(() => preview(d))
  }

  function end(e: PointerEvent) {
    const d = drag.current
    if (!d || e.pointerId !== d.pointer) return
    const moved = suppressClick.current
    d.x = e.clientX
    d.y = e.clientY
    const hit = moved && movable ? target(d) : null
    cancel()
    suppressClick.current = moved
    if (hit) onMove(d.source.id, hit.move.targetId, hit.move.side)
  }

  function abandon(e: PointerEvent) {
    if (drag.current?.pointer === e.pointerId) cancel()
  }
  return { list, suppressClick, begin, update, end, abandon }
}

export function SceneCards(props: Props) {
  const { board, scenes, visible, selectedId, view, onSelect, onMove, disabled, canMove } = props
  const structureOnly = (board as SceneBoardData & { structureOnly?: true }).structureOnly
  const movable = canMove && !disabled && visible.length > 1 && visible.length === scenes.length
  const sort = useCardDrag(props, movable)
  const numbers = useMemo(() => new Map(scenes.map((scene, i) => [scene.id, i + 1])), [scenes])
  const nodes = useMemo(() => new Map(board.nodes.map(n => [n.id, n.title])), [board.nodes])
  const cast = useMemo(() => new Map(board.characters.map(c => [c.id, c.name])), [board.characters])
  const statuses = useMemo(() => new Map(board.statuses.map(s => [s.id, s.name])), [board.statuses])
  const selected = useRef<HTMLButtonElement>(null)
  const index = visible.findIndex(scene => scene.id === selectedId)
  useLayoutEffect(() => {
    selected.current?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  }, [selectedId, index, view])

  function keyboard(e: KeyboardEvent<HTMLButtonElement>, i: number) {
    if (disabled || e.nativeEvent.isComposing || e.keyCode === 229 || e.ctrlKey || e.metaKey || e.shiftKey) return
    if (e.altKey) {
      if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return
      e.preventDefault()
      e.stopPropagation()
      const move = cardShortcut(visible, i, e.nativeEvent, movable)
      if (move) onMove(visible[i].id, move.targetId, move.side)
      return
    }
    const step = e.key === 'ArrowUp' || e.key === 'ArrowLeft' ? -1
      : e.key === 'ArrowDown' || e.key === 'ArrowRight' ? 1 : 0
    if (!step && e.key !== 'Home' && e.key !== 'End') return
    e.preventDefault()
    e.stopPropagation()
    const next = e.key === 'Home' ? 0 : e.key === 'End' ? visible.length - 1 : i + step
    sort.list.current?.children[next]?.querySelector('button')?.focus()
  }

  return <ol ref={sort.list} className="sc-cards" aria-label="场序" data-view={view} data-structure={structureOnly}
    onPointerMove={sort.update} onPointerUp={sort.end}
    onPointerCancel={sort.abandon} onLostPointerCapture={sort.abandon}>
    {visible.map((scene, i) => {
      const active = selectedId === scene.id
      const number = numbers.get(scene.id)
      const parent = scene.parentId === null ? '作品根级' : nodes.get(scene.parentId)
      const status = statuses.get(scene.status) ?? scene.status
      const people = scene.characterIds.map(id => cast.get(id) ?? '人物不可用').join('、')
      const place = [scene.place, scene.time].filter(Boolean).join(' · ')
      return <li key={scene.id} data-scene-index={i}>
        <button type="button" data-scene-id={scene.id} disabled={disabled} ref={active ? selected : undefined}
          aria-pressed={active} aria-label={scene.title}
          aria-description={`第 ${number} 场，${parent}` + (structureOnly ? '' : `，${status}，进度 ${scene.progress}%`)}
          aria-keyshortcuts={movable ? 'Alt+ArrowUp Alt+ArrowDown' : undefined}
          title={scene.title + (movable ? '　拖动调整同级场序 · Alt+↑ / ↓' : '')}
          onKeyDown={e => keyboard(e, i)}
          onPointerDown={e => sort.begin(e, scene)}
          onClick={e => { if (!e.detail || !sort.suppressClick.current) onSelect(scene.id) }}>
          <span className="sc-number">{movable && <Icon name="grip" size={14}/>}{String(number).padStart(3, '0')}</span>
          <span className="sc-parent" title={parent}>{parent}</span>
          {!structureOnly && <span className="sc-status" title={status}>{status}</span>}
          <strong>{scene.title}</strong>
          <span className="sc-summary">{scene.summary || '暂无摘要'}</span>
          {!structureOnly && <>
            <span className="sc-place" title={place}><Icon name="pin" size={13}/><span>{place || '未设时间地点'}</span></span>
            <span className="sc-cast" title={people}><Icon name="people" size={13}/><span>{people || '未选人物'}</span></span>
            <span className="sc-progress" data-complete={scene.progress === 100}>
              <span><span style={{width: scene.progress + '%'}}/></span>{scene.progress}%
            </span>
          </>}
        </button>
      </li>
    })}
    {!visible.length && <li className="sc-no-scenes">{scenes.length ? '没有匹配的场景' : '当前作品还没有场景'}</li>}
  </ol>
}
