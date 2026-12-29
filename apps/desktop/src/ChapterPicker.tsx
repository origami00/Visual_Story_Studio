import { useMemo, useState } from 'react'
import type { Chapter } from './native'
import { chapterRange, exportChapters, moveChapter, toggleChapter } from './exportSelection'
import './export-selection.css'

const modes = { whole: '整部作品', current: '当前章节', range: '连续范围', custom: '自选章节' } as const
type Mode = keyof typeof modes
const pageSize = 40

export function ExportSelection({ chapters, currentId, ids, onChange, orderLabel = '导出顺序' }: {
  chapters: Chapter[]; currentId: string; ids: string[]; onChange: (ids: string[]) => void
  orderLabel?: string
}) {
  const catalog = useMemo(() => exportChapters(chapters), [chapters])
  const all = useMemo(() => catalog.map(chapter => chapter.id), [catalog])
  const byId = useMemo(() => new Map(catalog.map(chapter => [chapter.id, chapter])), [catalog])
  const order = useMemo(() => new Map(ids.map((id, index) => [id, index + 1])), [ids])
  const [mode, setMode] = useState<Mode>(() =>
    ids.length === all.length && ids.every((id, i) => id === all[i]) ? 'whole' : 'custom')
  const [start, setStart] = useState('1')
  const [end, setEnd] = useState(String(all.length))
  const [query, setQuery] = useState('')
  const [ordered, setOrdered] = useState(mode === 'custom')
  const [page, setPage] = useState(0)
  const inOrder = mode !== 'custom' || ordered
  const visible = useMemo(() => {
    const list = inOrder ? ids.flatMap(id => byId.get(id) ?? []) : catalog
    const term = query.trim().toLowerCase()
    return term ? list.filter(row => row.title.toLowerCase().includes(term) || String(row.number) === term) : list
  }, [catalog, byId, ids, query, inOrder])
  const pages = Math.ceil(visible.length / pageSize)
  const currentPage = Math.max(0, Math.min(page, pages - 1))
  const rows = visible.slice(currentPage * pageSize, (currentPage + 1) * pageSize)
  const range = useMemo(() => chapterRange(all, start, end), [all, start, end])
  function choose(value: Mode) {
    setMode(value)
    setPage(0)
    setQuery('')
    if (value === 'whole') onChange(all)
    if (value === 'current') onChange(byId.has(currentId) ? [currentId] : [])
    if (value === 'range') onChange(range)
  }
  function changeRange(value: string, first: boolean) {
    if (first) setStart(value)
    else setEnd(value)
    onChange([])
    setPage(0)
  }
  return <section className="export-selection" aria-label="章节范围">
    <header><strong>章节范围</strong><small aria-live="polite">已选 {ids.length} / {all.length} 章</small></header>
    <div role="group" aria-label="选择方式" className="export-selection-modes">
      {(Object.keys(modes) as Mode[]).map(value => <button type="button" key={value}
        aria-pressed={mode === value} disabled={value === 'current' && !byId.has(currentId)}
        onClick={() => choose(value)}>{modes[value]}</button>)}
    </div>
    {mode === 'range' && <div className="export-selection-tools">
      <label>起始章序<input type="number" min="1" max={all.length} value={start}
        onChange={e => changeRange(e.target.value, true)}/></label>
      <label>结束章序<input type="number" min="1" max={all.length} value={end}
        onChange={e => changeRange(e.target.value, false)}/></label>
      <button type="button" disabled={!range.length} onClick={() => onChange(range)}>应用范围</button>
      {!range.length && <small>请输入 1 至 {all.length} 之间的连续章序，起始章序应小于或等于结束章序。</small>}
    </div>}
    {mode === 'custom' && <div className="export-selection-tools">
      <button type="button" aria-pressed={ordered} onClick={() => { setOrdered(!ordered); setPage(0) }}>仅看{orderLabel}</button>
      <button type="button" disabled={!ids.length} onClick={() => { onChange([]); setOrdered(false); setPage(0) }}>清空选择</button>
    </div>}
    {(catalog.length > pageSize || mode === 'custom') && <input className="export-selection-search" type="search"
      aria-label="查找章节" placeholder="按章名或原章序查找" value={query}
      onChange={e => { setQuery(e.target.value); setPage(0) }}/>}
    <div className="export-selection-list" tabIndex={0} role="region" aria-label={inOrder ? orderLabel : '作品目录'}>
      {rows.map(row => {
        const position = order.get(row.id)
        const name = '第 ' + row.number + ' 章 · ' + row.title
        return <div className="export-selection-row" key={row.id}>
          <label title={name}>{mode === 'custom' && <input type="checkbox" data-chapter-id={row.id}
            aria-label={name} checked={position !== undefined} onChange={() => onChange(toggleChapter(ids, row.id))}/>}
            <span className="export-selection-num">{row.number}</span><span className="export-selection-title">{row.title}</span>
          </label>
          {mode === 'custom' && position !== undefined && <div className="export-selection-order">
            <small title={orderLabel + ' ' + position}>{position}</small>
            {([-1, 1] as const).map(step => <button type="button" key={step} data-chapter-id={row.id}
              data-move={step < 0 ? 'up' : 'down'} aria-label={(step < 0 ? '上移' : '下移') + name}
              title={step < 0 ? '上移' : '下移'} disabled={position + step < 1 || position + step > ids.length}
              onClick={() => {
                onChange(moveChapter(ids, row.id, step))
                if (ordered && !query.trim()) setPage(Math.floor((position - 1 + step) / pageSize))
              }}>{step < 0 ? '↑' : '↓'}</button>)}
          </div>}
        </div>
      })}
      {!rows.length && <small>{query ? '未找到匹配章节' : '尚未选择章节'}</small>}
    </div>
    {pages > 1 && <nav aria-label="章节分页" className="export-selection-pages">
      <button type="button" disabled={!currentPage} onClick={() => setPage(currentPage - 1)}>上一页</button>
      <small>{currentPage + 1} / {pages}</small>
      <button type="button" disabled={currentPage + 1 >= pages} onClick={() => setPage(currentPage + 1)}>下一页</button>
    </nav>}
  </section>
}
