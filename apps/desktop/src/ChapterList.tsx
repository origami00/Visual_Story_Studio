import { memo, useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react'
import { Icon } from './Icons'
import { clamp } from './layout'
import type { Chapter, Work } from './native'
import { chapterCount, stamp } from './settings'
import type { Action } from './UI'
import './chapter-list.css'

type Props = {
  work: Work
  currentId: string
  disabled: boolean
  modified: boolean
  onSelect: (id: string) => void
  onMove: (id: string, index: number) => void
  onAction: (kind: 'create' | 'rename' | 'archive' | 'restore' | 'merge', id: string) => void
  onNewWork: () => void
  onSwitchWork: (workId: string) => void
  works: Work[]
}

type Anchor = { id: string; button: HTMLButtonElement }

function ChapterMenu({ anchor, title, actions, close }: {
  anchor: Anchor; title: string; actions: Action[]; close: () => void
}) {
  const ref = useRef<HTMLDialogElement>(null)
  // The desk clips its panes. Use the same native top layer as its area menu.
  useLayoutEffect(() => {
    const menu = ref.current!
    const rect = anchor.button.getBoundingClientRect()
    menu.showModal()
    const right = rect.right + 4
    const left = right + menu.offsetWidth < innerWidth ? right : rect.left - menu.offsetWidth - 4
    menu.style.left = clamp(left, 5, innerWidth - menu.offsetWidth - 5) + 'px'
    menu.style.top = clamp(rect.top - 4, 5, innerHeight - menu.offsetHeight - 5) + 'px'
    return () => menu.close()
  }, [anchor])

  return <dialog ref={ref} className="chapter-menu" aria-label={title + '的章节操作'} onCancel={close}
    onClick={e => { if (e.target === e.currentTarget) close() }}
    onKeyDown={e => {
      e.stopPropagation()
      if (!['ArrowUp', 'ArrowDown', 'Home', 'End'].includes(e.key)) return
      e.preventDefault()
      const items = [...e.currentTarget.querySelectorAll<HTMLButtonElement>('button:enabled')]
      const i = items.indexOf(document.activeElement as HTMLButtonElement)
      const step = e.key === 'ArrowUp' ? -1 : 1
      items[e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 : (i + step + items.length) % items.length]?.focus()
    }}>
    <div role="menu" aria-label={title}>
      <div className="chapter-title" title={title}>{title}</div>
      {actions.map(action => <button key={action.label} role="menuitem" aria-label={action.label}
        className={'menu-item' + (action.separate ? ' separate' : '')} disabled={action.disabled}
        onClick={() => { close(); action.execute() }}>
        <Icon name={action.icon} size={15}/>{action.label}
      </button>)}
    </div>
  </dialog>
}

type Drag = {
  pointer: number; button: HTMLButtonElement; id: string; from: number
  startX: number; startY: number; x: number; y: number; frame?: number
}

// Keep the drag inside this desk pane, including when another pane shows the same work.
function useChapterSort(disabled: boolean, onMove: Props['onMove']) {
  const list = useRef<HTMLDivElement>(null)
  const drag = useRef<Drag | null>(null)
  const moved = useRef(false)
  const [cue, mark] = useState<{ from: number; to: number }>()

  function stop() {
    const d = drag.current
    if (!d) return
    drag.current = null
    if (d.frame !== undefined) cancelAnimationFrame(d.frame)
    if (d.button.hasPointerCapture(d.pointer)) d.button.releasePointerCapture(d.pointer)
    mark(undefined)
  }

  useLayoutEffect(() => {
    if (disabled) return
    function escape(e: globalThis.KeyboardEvent) {
      if (drag.current && e.key === 'Escape') {
        e.preventDefault()
        e.stopPropagation()
        moved.current = true
        stop()
      }
    }
    window.addEventListener('keydown', escape, true)
    window.addEventListener('blur', stop)
    return () => {
      window.removeEventListener('keydown', escape, true)
      window.removeEventListener('blur', stop)
      stop()
    }
  }, [disabled])

  function target(x: number, y: number) {
    const hit = document.elementFromPoint(x, y)
    const host = list.current
    if (!hit || !host?.contains(hit)) return -1
    const row = hit.closest<HTMLElement>('[data-chapter-index]')
    if (row) return Number(row.dataset.chapterIndex)
    // Dropping into the empty space below a short list means "move to end".
    const last = host.lastElementChild
    return hit === host && last instanceof HTMLElement && y >= last.getBoundingClientRect().bottom
      ? Number(last.dataset.chapterIndex) : -1
  }
  function preview(d: Drag) {
    const host = list.current!
    const box = host.getBoundingClientRect()
    const edge = Math.min(24, box.height / 4)
    const before = host.scrollTop
    if (d.x >= box.left && d.x < box.right && d.y >= box.top && d.y < box.bottom) {
      if (d.y < box.top + edge) host.scrollTop -= 6
      else if (d.y > box.bottom - edge) host.scrollTop += 6
    }
    const to = target(d.x, d.y)
    mark(old => old?.to === to ? old : { from: d.from, to })
    d.frame = host.scrollTop !== before ? requestAnimationFrame(() => preview(d)) : undefined
  }
  function begin(e: PointerEvent<HTMLButtonElement>, id: string, from: number) {
    if (e.button !== 0 || !e.isPrimary || drag.current) return
    moved.current = false
    if (disabled) return
    e.currentTarget.setPointerCapture(e.pointerId)
    drag.current = { pointer: e.pointerId, button: e.currentTarget, id, from,
      startX: e.clientX, startY: e.clientY, x: e.clientX, y: e.clientY }
  }
  function update(e: PointerEvent) {
    const d = drag.current
    if (!d || d.pointer !== e.pointerId || disabled) return
    if (!moved.current && Math.max(Math.abs(e.clientY - d.startY), Math.abs(e.clientX - d.startX)) < 5) return
    moved.current = true
    d.x = e.clientX
    d.y = e.clientY
    if (d.frame === undefined) preview(d)
  }
  function finish(e: PointerEvent) {
    const d = drag.current
    if (!d || d.pointer !== e.pointerId) return
    stop()
    if (disabled || !moved.current) return
    const to = target(e.clientX, e.clientY)
    if (to >= 0 && to !== d.from) onMove(d.id, to)
  }
  return { list, cue, moved, begin, update, finish, stop }
}

const CharacterCount = memo(function CharacterCount({ chapter }: { chapter: Chapter }) {
  const characters = chapterCount(chapter).characters.toLocaleString('zh-CN')
  return <small className="chapter-count" title={characters + ' 字符'}>{characters}</small>
})

export function ChapterList(props: Props) {
  return <Directory key={props.work.id} {...props}/>
}

function Directory({ work, currentId, disabled, modified, onSelect, onMove, onAction, onNewWork, onSwitchWork, works }: Props) {
  const active = work.chapters.filter(chapter => !chapter.archived)
  const archived = work.chapters.filter(chapter => chapter.archived)
  const [books, showBooks] = useState(false)
  const [bin, showBin] = useState(false)
  const [search, showSearch] = useState(false)
  const [filter, setFilter] = useState('')
  const [menu, open] = useState<Anchor>()
  const id = useId()
  const selected = useRef<HTMLButtonElement>(null)
  const searchButton = useRef<HTMLButtonElement>(null)
  const input = useRef<HTMLInputElement>(null)
  const sort = useChapterSort(disabled || books || active.length < 2, onMove)
  const query = filter.trim().toLowerCase()
  const matches = (item: Work | Chapter) => !query || item.title.toLowerCase().includes(query)
  const visible = (books ? works : active).filter(matches)
  const currentIndex = active.findIndex(chapter => chapter.id === currentId)

  function tab(next: boolean) {
    showBooks(next)
    showBin(false)
    showSearch(false)
    setFilter('')
    open(undefined)
  }
  function choose(workId: string) {
    if (workId === work.documentId) tab(false)
    onSwitchWork(workId)
  }
  useLayoutEffect(() => tab(false), [currentId])
  useLayoutEffect(() => {
    if (!books && !query) selected.current?.scrollIntoView({ block: 'nearest' })
  }, [currentId, currentIndex, books, query])
  useLayoutEffect(() => {
    if (search) input.current?.focus()
  }, [search])
  useEffect(() => {
    if (disabled) open(undefined)
  }, [disabled])

  function keyboard(e: KeyboardEvent<HTMLButtonElement>, chapter: Chapter, index: number) {
    if (disabled || e.ctrlKey || e.shiftKey || e.metaKey) return
    const step = e.key === 'ArrowUp' ? -1 : e.key === 'ArrowDown' ? 1 : 0
    if (e.altKey && step) {
      e.preventDefault()
      if (!e.repeat && active[index + step]) onMove(chapter.id, index + step)
      return
    }
    if (e.altKey || (!step && e.key !== 'Home' && e.key !== 'End')) return
    e.preventDefault()
    const buttons = [...sort.list.current!.querySelectorAll<HTMLButtonElement>('[data-chapter-id]')]
    const next = e.key === 'Home' ? 0 : e.key === 'End' ? buttons.length - 1 : buttons.indexOf(e.currentTarget) + step
    buttons[next]?.focus()
  }
  function actions(index: number): Action[] {
    const chapter = active[index]
    return [
      { label: '重命名', icon: 'pen', execute: () => onAction('rename', chapter.id) },
      { label: '上移', icon: 'up', disabled: !index, execute: () => onMove(chapter.id, index - 1) },
      { label: '下移', icon: 'down', disabled: index === active.length - 1, execute: () => onMove(chapter.id, index + 1) },
      { label: '合并到上一章', icon: 'merge', disabled: !index, execute: () => onAction('merge', chapter.id) },
      { label: '移入回收站', icon: 'trash', separate: true, disabled: active.length === 1,
        execute: () => onAction('archive', chapter.id) },
    ]
  }
  const menuIndex = menu ? active.findIndex(chapter => chapter.id === menu.id) : -1
  const tabs = ['章节', '作品']
  const searchTitle = books ? '查找作品' : '查找章节'
  const empty = <div className="empty-message">找不到{books ? '作品' : '章节'}
    <button disabled={disabled} onClick={() => { setFilter(''); input.current?.focus() }}>清空搜索</button>
  </div>

  return <div className="chapter-panel project-tree pane-fill">
    <div className="chapter-toolbar">
      <div role="tablist" aria-label="目录">
        {tabs.map((label, i) => <button key={label} role="tab" id={id + i} aria-controls={id + 'panel'}
          aria-selected={books === !!i} tabIndex={books === !!i ? 0 : -1} disabled={disabled}
          onClick={() => tab(!!i)} onKeyDown={e => {
            if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) return
            e.preventDefault()
            const next = e.key === 'Home' ? false : e.key === 'End' ? true : !books
            tab(next)
            document.getElementById(id + Number(next))?.focus()
          }}>{label}<small aria-hidden="true">{i ? works.length : active.length}</small></button>)}
      </div>
      <button ref={searchButton} className="tool" disabled={disabled} title={searchTitle} aria-label={searchTitle}
        aria-pressed={search} onClick={() => { setFilter(''); showSearch(!search) }}><Icon name="search" size={14}/></button>
    </div>
    <div className="chapter-body" role="tabpanel" id={id + 'panel'} aria-labelledby={id + Number(books)}>
      {search ? <label className="search">
        <Icon name="search" size={14}/><input type="search" ref={input} value={filter} placeholder={searchTitle}
          aria-label={searchTitle} disabled={disabled} onChange={e => setFilter(e.target.value)}
          onKeyDown={e => {
            if (e.nativeEvent.isComposing || e.keyCode === 229) return
            if (e.key === 'Escape') {
              e.preventDefault()
              setFilter('')
              showSearch(false)
              searchButton.current?.focus()
            } else if (e.key === 'Enter' && visible.length) {
              if (books && 'documentId' in visible[0]) choose(visible[0].documentId)
              else onSelect(visible[0].id)
            }
          }}/>
      </label> : !books && <button className="chapter-work" title={'切换作品 · ' + work.title} disabled={disabled}
        aria-label={'切换作品 · ' + work.title} onClick={() => tab(true)}>
        <Icon name="book" size={15}/><span className="chapter-title">{work.title}</span><Icon name="down" size={13}/>
      </button>}
      {books ? <>
        <div className="scroll works">
          {works.filter(matches).map(item => <button key={item.documentId} className="work-row" title={item.title}
            aria-pressed={item.documentId === work.documentId} disabled={disabled} onClick={() => choose(item.documentId)}>
            <Icon name="document" size={15}/><span>{item.title}</span>
            {item.documentId === work.documentId && modified && <i className="modified" title="未保存"/>}
          </button>)}
          {!visible.length && empty}
        </div>
        <button className="create-row" disabled={disabled} onClick={onNewWork}><Icon name="plus" size={14}/>新建作品<kbd>Ctrl N</kbd></button>
      </> : <>
        <div className="scroll chapter-rows" ref={sort.list} onPointerMove={sort.update} onPointerUp={sort.finish}
          onPointerCancel={sort.stop} onLostPointerCapture={sort.stop}>
          {active.map((chapter, index) => {
            if (!matches(chapter)) return null
            const current = chapter.id === currentId
            const label = chapter.title + '的章节操作'
            const cue = sort.cue
            return <div key={chapter.id} className="chapter-row" data-chapter-index={index}
              data-dragging={cue?.from === index}
              data-drop={cue?.to === index && cue.from !== index ? (cue.from < index ? 'after' : 'before') : undefined}>
              <button className="chapter-select" ref={current ? selected : undefined}
                data-chapter-id={chapter.id} aria-pressed={current} aria-label={chapter.title} disabled={disabled}
                aria-description={'第 ' + (index + 1) + ' 章，共 ' + active.length + ' 章' + (current && modified ? '，未保存' : '')}
                aria-keyshortcuts={active.length > 1 ? 'Alt+ArrowUp Alt+ArrowDown' : undefined}
                title={chapter.title + (active.length > 1 ? '　拖动排序 · Alt+↑ / ↓' : '')}
                onPointerDown={e => sort.begin(e, chapter.id, index)} onKeyDown={e => keyboard(e, chapter, index)}
                onClick={e => { if (!e.detail || !sort.moved.current) onSelect(chapter.id) }}>
                <span className="chapter-number">{String(index + 1).padStart(2, '0')}</span>
                <span className="chapter-title">{chapter.title}</span>
                {current && modified && <i className="modified" title="未保存"/>}
                <CharacterCount chapter={chapter}/>
              </button>
              <button className="chapter-more" title={label} aria-label={label} disabled={disabled}
                aria-haspopup="menu" aria-expanded={menu?.id === chapter.id}
                onClick={e => open({ id: chapter.id, button: e.currentTarget })}><Icon name="more" size={17}/></button>
            </div>
          })}
          {!visible.length && empty}
        </div>
        <div className="chapter-controls">
          <button disabled={disabled} aria-label="新建章节" title="在当前章后新建章节　Ctrl+Shift+N"
            aria-keyshortcuts="Control+Shift+N" onClick={() => onAction('create', currentId)}>
            <Icon name="plus" size={15}/>新建章节
          </button>
          <button disabled={disabled} aria-label="回收站" aria-expanded={bin} aria-controls={id + 'bin'}
            title={'回收站 · ' + archived.length + ' 章'} onClick={() => showBin(!bin)}>
            <Icon name="trash" size={14}/>回收站{archived.length > 0 && <small>{archived.length}</small>}
          </button>
        </div>
        <div id={id + 'bin'} className="scroll chapter-bin" hidden={!bin}>
          {!archived.length && <div className="empty-message">回收站是空的</div>}
          {bin && archived.map(chapter => <div key={chapter.id} className="chapter-removed">
            <div><div className="chapter-title" title={chapter.title}>{chapter.title}</div>
              <small className="chapter-title" title={'上次更新 ' + stamp(chapter.updatedAt, true)}>
                {chapter.text.trimStart().match(/^[^\r\n]{1,64}/u)?.[0] || '空白正文'}
              </small></div>
            <button aria-label={'恢复 ' + chapter.title} title={'恢复 ' + chapter.title} disabled={disabled}
              onClick={() => onAction('restore', chapter.id)}><Icon name="undo" size={14}/>恢复</button>
          </div>)}
        </div>
        {menu && !disabled && menuIndex >= 0 && <ChapterMenu anchor={menu} title={active[menuIndex].title}
          actions={actions(menuIndex)} close={() => open(undefined)}/>}
      </>}
    </div>
  </div>
}
