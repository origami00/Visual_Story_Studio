import { useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import type { FileCompareInputs } from './fileAdoption'
import {
  chapterLabels, directoryKinds, directoryRows, directoryScope, findRows, shortMark,
  type DirectoryFilter, type DirectoryKind,
} from './fileDirectoryModel'
import { fileExcerpt, nextDifferenceLimit } from './fileCompareModel'
import type { FileReview } from './fileCompareReview'
import { fileBoundary } from './fileDifferences'
import { Icon } from './Icons'
import { MarkedExcerpt } from './MarkedText'
import type { Work } from './native'
import './file-directory.css'

const pageSize = 10
const filters = { all: '全部', pending: '待核对', kept: '已保留' } as const

export interface DirectorySelection {
  chapterId: string
  kind: DirectoryKind
}

interface Props {
  work: Work
  result: FileCompareInputs
  review: FileReview
  selection?: DirectorySelection
  expanding: boolean
  onExpand: () => void
  onStop: () => void
  error: string
  onClose: (scope: DirectorySelection, index?: number) => void
}

function SingleMatch({ result, index }: { result: FileCompareInputs; index: number }) {
  const { start, end, otherStart, otherEnd } = result.ranges[index]
  const before = useMemo(() => fileExcerpt(result.source.text, start, end), [result.source, start, end])
  const after = useMemo(() => fileExcerpt(result.reference.text, otherStart, otherEnd), [result.reference, otherStart, otherEnd])
  return <div className="directory-sample">
    <div className="compare-passage current">
      <div className="compare-caption"><strong>已保存正文</strong>{before.shortened && <small>仅显示开头</small>}</div>
      <MarkedExcerpt context={before} label="已保存正文片段"/>
    </div>
    <div className="compare-passage other">
      <div className="compare-caption"><strong>外部稿</strong>{after.shortened && <small>仅显示开头</small>}</div>
      <MarkedExcerpt context={after} label="外部稿片段"/>
    </div>
  </div>
}

export function FileCompareDirectory({ work, result, review, selection, expanding, onExpand, onStop, error, onClose }: Props) {
  const title = useId()
  const hint = useId()
  const dialog = useRef<HTMLDialogElement>(null)
  const search = useRef<HTMLInputElement>(null)
  const list = useRef<HTMLDivElement>(null)
  const cancel = useRef<HTMLButtonElement>(null)
  const restoreSearch = useRef(false)
  const composing = useRef(false)
  const focusRow = useRef<number | undefined>(undefined)
  const selected = review.inspecting ?? review.index
  const [query, setQuery] = useState('')
  const [filter, setFilter] = useState<DirectoryFilter>('all')
  const [chapterId, setChapterId] = useState(selection?.chapterId ?? '')
  const [kind, setKind] = useState<DirectoryKind>(selection?.kind ?? 'all')
  const { source, reference, ranges } = result
  // Include every compared chapter, even those wholly inside a group.
  // Keep the option list stable as the author types a phrase.
  const chapters = useMemo(() => {
    const labels = chapterLabels(work)
    return source.chapterIds.map(id => <option key={id} value={id}>{labels.get(id)}</option>)
  }, [source, work])
  const allRows = useMemo(() => directoryRows(result, work), [result, work])
  const { rows, counts } = useMemo(() => directoryScope(result, allRows, review.kept, chapterId, kind),
    [result, allRows, review.kept, chapterId, kind])
  const matches = useMemo(() => findRows(result, rows, review.kept, filter, query),
    [result, rows, review.kept, filter, query])
  // Locate the global cursor within this chapter/type. After an edit it may
  // sit between matches or beyond the last one, in which case wrap around.
  const [page, setPage] = useState(() =>
    Math.floor(Math.max(0, matches.findIndex(row => row.index >= selected)) / pageSize))
  const filtered = !!chapterId || kind !== 'all' || filter !== 'all' || !!query
  const pages = Math.ceil(matches.length / pageSize)
  const start = page * pageSize
  const left = useMemo(() => fileBoundary(source.text), [source.text])
  const right = useMemo(() => fileBoundary(reference.text), [reference.text])
  const nextLimit = nextDifferenceLimit(result)
  const group = nextLimit ? '合并段，可展开后续' : '合并段，请分章核对'
  const partial = result.truncated && (!chapterId ||
    source.chapterIds.indexOf(chapterId) >= source.chapterIds.indexOf(allRows.at(-1)!.chapterId))
  const single = matches.length === 1 && matches[0].note !== '合并段'
  const buttons = () => list.current?.querySelectorAll<HTMLButtonElement>('button')
  useLayoutEffect(() => {
    if (expanding) {
      restoreSearch.current = true
      cancel.current?.focus()
    } else if (restoreSearch.current) {
      restoreSearch.current = false
      search.current?.focus()
    }
  }, [expanding])
  useLayoutEffect(() => {
    const el = dialog.current!
    el.showModal()
    search.current?.focus()
    list.current?.querySelector('[aria-current=true]')?.scrollIntoView({ block: 'nearest' })
    return () => el.close()
  }, [])
  useLayoutEffect(() => {
    if (focusRow.current !== undefined) {
      buttons()?.[focusRow.current]?.focus()
      focusRow.current = undefined
    }
  }, [page])

  function close(index?: number) {
    onClose({ chapterId, kind }, index)
  }
  function go(position: number) {
    if (!Number.isInteger(position) || position < 0 || position >= matches.length) return
    const target = Math.floor(position / pageSize)
    if (target === page) buttons()?.[position - start]?.focus()
    else {
      focusRow.current = position % pageSize
      setPage(target)
    }
  }
  function reset() {
    setPage(0)
    if (list.current) list.current.scrollTop = 0
  }
  function clear() {
    setKind('all')
    setChapterId('')
    setQuery('')
    setFilter('all')
    reset()
    search.current?.focus()
  }
  function keydown(event: KeyboardEvent<HTMLDialogElement>) {
    const { key, target } = event
    const ime = composing.current || event.nativeEvent.isComposing || event.keyCode === 229
    // Prevent the browser's repeated, non-cancelable Escape while the IME
    // still owns the search box. A pending expansion can be cancelled alone.
    if (key === 'Escape') {
      event.preventDefault()
      event.stopPropagation()
      if (!event.repeat && !ime) expanding ? onStop() : close()
      return
    }
    if (ime) return
    if (event.repeat && (key === 'Enter' || key === ' ' && target !== search.current)) {
      event.preventDefault()
      return
    }
    if (expanding) return
    if ((event.ctrlKey || event.metaKey) && key.toLowerCase() === 'f') {
      event.preventDefault()
      search.current?.focus()
      search.current?.select()
      return
    }
    if (event.ctrlKey || event.altKey || event.metaKey || target instanceof HTMLSelectElement ||
        target instanceof Element && target.closest('.compare-excerpt')) return
    if (key === 'Enter' && target === search.current) {
      event.preventDefault()
      if (matches[start]) close(matches[start].index)
      return
    }
    if (key === 'PageDown' || key === 'PageUp') {
      event.preventDefault()
      go(start + (key === 'PageDown' ? pageSize : -pageSize))
    } else if ((key === 'ArrowDown' || key === 'ArrowUp') && target instanceof HTMLElement) {
      if (target === search.current || target instanceof HTMLButtonElement && target.dataset.row !== undefined) {
        event.preventDefault()
        const offset = Number(target.dataset.row)
        if (target === search.current) go(key === 'ArrowDown' ? start : Math.min(start + pageSize, matches.length) - 1)
        else go(start + offset + (key === 'ArrowDown' ? 1 : -1))
      }
    }
  }

  return <dialog ref={dialog} className="compare-directory" aria-labelledby={title} aria-describedby={hint}
    onKeyDownCapture={keydown} onCancel={event => {
      event.preventDefault()
      if (!composing.current) expanding ? onStop() : close()
    }}
    onCompositionStartCapture={() => { composing.current = true }}
    onCompositionEndCapture={() => { composing.current = false }}
    onPointerDownCapture={event => {
      if (composing.current && (event.target as Element).closest('button')) event.preventDefault()
    }}
    onClickCapture={event => {
      if ((composing.current || event.detail > 1) && (event.target as Element).closest('button')) {
        event.preventDefault()
        event.stopPropagation()
      }
    }}>
    <header className="compare-head">
      <div><h2 id={title}>差异目录</h2>
        <p id={hint}>{nextLimit ? '末段已合并。展开后续可继续查找，保留当前筛选。'
          : result.truncated ? '末段已达到展开上限，请分章核对。' : '按对照顺序编号，重新对照后编号可能变化。'}</p>
      </div>
      {expanding ? <button type="button" key="cancel" ref={cancel} onClick={onStop}>取消展开</button>
        : nextLimit && <button type="button" key="more" onClick={onExpand}
          title={'最多展开到第 ' + nextLimit + ' 处'}>展开后续</button>}
      <button type="button" disabled={expanding} onClick={() => close()}>关闭目录</button>
    </header>
    <div className="directory-tools">
      <label><Icon name="search" size={17}/>
        <input type="search" ref={search} aria-label="查找差异" autoComplete="off" spellCheck={false} disabled={expanding}
          placeholder="改动文字、章名或 #编号" value={query} maxLength={256}
          onChange={event => { setQuery(event.target.value); reset() }}/>
      </label>
      <div role="group" aria-label="筛选状态">
        {(Object.keys(filters) as DirectoryFilter[]).map(key =>
          <button type="button" key={key} aria-pressed={key === filter} aria-label={filters[key]}
            aria-description={counts[key] + ' 处'} disabled={expanding}
            onClick={() => { setFilter(key); reset() }}>{filters[key]} {counts[key]}</button>)}
      </div>
    </div>
    <div className="directory-filters">
      <label>章节
        <select aria-label="筛选章节" disabled={expanding} value={chapterId} title="仅筛选目录，跨章差异按起点列出"
          onChange={event => { setChapterId(event.target.value); reset() }}>
          <option value="">全部章节</option>
          {chapters}
        </select>
      </label>
      <label>类型
        <select aria-label="差异类型" disabled={expanding} value={kind}
          onChange={event => { setKind(event.target.value as DirectoryKind); reset() }}>
          {Object.entries(directoryKinds).map(([id, title]) => <option key={id} value={id}>{title}</option>)}
        </select>
      </label>
      <button type="button" onClick={clear} disabled={!filtered || expanding}>清除筛选</button>
    </div>
    <div className="directory-columns" aria-hidden="true">
      <span>编号</span><span>章节</span><span>已保存正文</span><span/><span>外部稿</span>
    </div>
    <div className="directory-rows" ref={list}>
      {matches.slice(start, start + pageSize).map(({ index, chapter, line, note }, offset) => {
        const { start: from, end, otherStart, otherEnd } = ranges[index]
        const kept = review.kept.has(index)
        const state = kept ? '已保留' : '待核对'
        const grouped = note === '合并段'
        const before = grouped ? '' : shortMark(source.text, from, end, left)
        const after = grouped ? '' : shortMark(reference.text, otherStart, otherEnd, right)
        const caption = grouped ? group : (note ? note + '，' : '') + '原文' + before + '，外部稿' + after
        return <button key={index} type="button" className="directory-row" data-row={offset} disabled={expanding}
          aria-label={'第 ' + (index + 1) + ' 处，' + state + '，' + chapter + '，第 ' + line + ' 行，' + caption}
          aria-current={index === selected ? 'true' : undefined} onClick={() => close(index)}>
          <span className="directory-number">#{index + 1}<small data-kept={kept}>{state}</small></span>
          <span className="directory-chapter"><bdi title={chapter}>{chapter}</bdi>
            <small>第 {line} 行{!grouped && note && ' · ' + note}</small></span>
          {grouped ? <span className="directory-group">{group}</span> : <>
            <bdi className="directory-before">{before}</bdi>
            <Icon name="arrow" size={16}/>
            <bdi className="directory-after">{after}</bdi>
          </>}
        </button>
      })}
      {single && <SingleMatch result={result} index={matches[0].index}/>}
      {!matches.length && <div className="compare-center">
        <Icon name="search" size={27}/>
        <h3>没有符合条件的差异</h3>
        <p>{filter === 'kept' && !counts.kept ? '当前范围内没有保留的原文。'
          : partial && nextLimit ? '还有未展开的差异。点击「展开后续」继续查找。'
          : partial ? '末段未逐处列出，请缩小选章范围。' : '可清除筛选，或用 # 加编号查找。'}</p>
      </div>}
    </div>
    {error && <p role="alert">{error}</p>}
    <footer>
      <span role="status">{expanding ? '正在展开后续差异…' : '找到 ' + matches.length + ' 处' +
        (single ? ' · 选中该行可定位' : pages ? ' · 第 ' + (page + 1) + ' / ' + pages + ' 页' : '')}</span>
      <button type="button" disabled={expanding || !page} onClick={() => go(start - pageSize)}>上一页</button>
      <button type="button" disabled={expanding || page + 1 >= pages} onClick={() => go(start + pageSize)}>下一页</button>
    </footer>
  </dialog>
}
