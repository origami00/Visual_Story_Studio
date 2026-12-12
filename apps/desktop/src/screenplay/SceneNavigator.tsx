import { useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { Icon } from '../Icons'
import type { Elements } from './model'
import { canMoveScene, filterScenes, moveScene, sceneIndex } from './scenes'
import './scenes.css'

interface Props {
  lines: Elements
  activeKey: string
  disabled: boolean
  onJump: (key: string) => void
  onReorder: (lines: Elements, activeKey: string) => void
}

// Bound the number of buttons in long productions, including when filtering.
const pageSize = 60

export function SceneNavigator({ lines, activeKey, disabled, onJump, onReorder }: Props) {
  const [filter, setFilter] = useState('')
  const [page, setPage] = useState(0)
  const list = useRef<HTMLDivElement>(null)
  const search = useRef<HTMLInputElement>(null)
  const index = useMemo(() => sceneIndex(lines), [lines])
  const matches = useMemo(() => filterScenes(index, filter), [index, filter])
  const filtering = !!filter.trim()
  const count = index.length - (index[0]?.preamble ? 1 : 0)
  const offset = lines.findIndex(line => line.key === activeKey)
  const current = index.findIndex(scene => scene.start <= offset && offset < scene.end)
  const active = index[current]
  const pages = Math.max(1, Math.ceil(matches.length / pageSize))
  const shownPage = Math.min(page, pages - 1)
  const visible = matches.slice(shownPage * pageSize, (shownPage + 1) * pageSize)
  const selected = visible.find(hit => hit.scene === active)
  const tabStop = selected ?? visible[0]

  useLayoutEffect(() => {
    if (!filtering && current >= 0) setPage(Math.floor(current / pageSize))
  }, [current, active?.key, filtering])
  useLayoutEffect(() => {
    if (list.current) list.current.scrollTop = 0
  }, [shownPage, filter])
  useLayoutEffect(() => {
    if (!filtering) list.current?.querySelector('[aria-current]')?.scrollIntoView({ block: 'nearest' })
  }, [current, active?.key, shownPage, filtering])

  function changeFilter(value: string) {
    setFilter(value)
    setPage(0)
  }
  function reorder(direction: -1 | 1) {
    if (disabled || filtering || !selected) return
    const next = moveScene(lines, activeKey, direction)
    if (next !== lines) onReorder(next, activeKey)
  }
  function navigate(event: KeyboardEvent, position?: number) {
    if (disabled || event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return
    const key = event.key
    if (key === 'Escape' && filter) {
      event.preventDefault()
      event.stopPropagation()
      changeFilter('')
      search.current?.focus()
      return
    }
    if (!visible.length) return
    let target: number
    if (key === 'ArrowDown') target = position === undefined ? 0 : position + 1
    else if (key === 'ArrowUp') target = position === undefined ? visible.length - 1 : position - 1
    else if (position !== undefined && key === 'Home') target = 0
    else if (position !== undefined && key === 'End') target = visible.length - 1
    else if (position === undefined && key === 'Enter') {
      event.preventDefault()
      event.stopPropagation()
      if (!event.repeat) onJump(visible[0].targetKey)
      return
    } else return
    event.preventDefault()
    event.stopPropagation()
    if (target < 0) search.current?.focus()
    else list.current?.querySelectorAll('button')[target]?.focus()
  }

  return <nav className="sp-nav-panel" aria-label="场次导航">
    <div className="sp-nav-toolbar">
      <strong>场次</strong>
      <small aria-live="polite">{filtering ? matches.length + ' 项匹配' : count + ' 场'}</small>
      {([-1, 1] as const).map(direction => {
        const label = direction === -1 ? '上移整场' : '下移整场'
        const locked = active?.readOnly || index[current + direction]?.readOnly
        return <button key={direction} type="button" aria-label={label}
          title={filtering ? '清除筛选后可调整场序' : !selected ? '请先选择本页场景'
            : locked ? '不能移动含只读内容的场景' : label}
          disabled={disabled || filtering || !selected || !canMoveScene(index, current, direction)}
          onClick={() => reorder(direction)}>
          <Icon name={direction === -1 ? 'up' : 'down'} size={16}/>
        </button>
      })}
    </div>
    <div className="sp-nav-search">
      <Icon name="search" size={14}/>
      <input ref={search} type="text" aria-label="筛选场号、场景或人物" placeholder="场号、场景或人物"
        disabled={disabled} value={filter} onChange={event => changeFilter(event.target.value)}
        onKeyDown={event => navigate(event)}/>
      {filter && <button type="button" aria-label="清除筛选" title="清除筛选" disabled={disabled}
        onClick={() => { changeFilter(''); search.current?.focus() }}>
        <Icon name="close" size={14}/>
      </button>}
    </div>
    <div className="sp-nav-list" ref={list}>
      {!count && !filtering && <p className="sp-nav-note">添加场景标题后自动分场。</p>}
      {!visible.length && filtering && <p className="sp-nav-note">未找到匹配的场景或人物。</p>}
      {visible.map((hit, i) => {
        const { scene, targetKey, speaker } = hit
        const { number, title, speakers, preamble } = scene
        const names = speakers.map(item => item.name).join('、')
        const summary = speaker ? '定位到 ' + speaker : names || (scene.end - scene.start - (preamble ? 0 : 1)) + ' 段'
        const tooltip = [!preamble && (scene.manual ? '手填场号 ' : '自动场号 ') + number, title,
          scene.duplicate && '场号重复', scene.readOnly && '含只读内容', summary].filter(Boolean).join(' · ')
        return <button key={scene.key} type="button" className="sp-nav-item"
          aria-current={scene === active ? 'location' : undefined} tabIndex={hit === tabStop ? 0 : -1}
          onClick={() => onJump(targetKey)} onKeyDown={event => navigate(event, i)}
          title={tooltip} disabled={disabled}>
          <span className="sp-nav-number">{number || '—'}</span>
          <span className="sp-nav-copy">
            <span className="sp-nav-title">{title}</span>
            <span className="sp-nav-meta">
              {scene.duplicate && <b>场号重复</b>}
              {scene.readOnly && <span>含只读</span>}
              <span className="sp-nav-summary">{summary}</span>
            </span>
          </span>
        </button>
      })}
    </div>
    {pages > 1 && <div className="sp-nav-pages">
      <button type="button" disabled={disabled || shownPage === 0} aria-label="上一页场次"
        onClick={() => setPage(shownPage - 1)}><Icon name="left" size={15}/></button>
      <small aria-live="polite">{shownPage + 1} / {pages}</small>
      <button type="button" disabled={disabled || shownPage === pages - 1} aria-label="下一页场次"
        onClick={() => setPage(shownPage + 1)}><Icon name="right" size={15}/></button>
    </div>}
  </nav>
}
