import { useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import type { FileCompareInputs } from './fileAdoption'
import { directoryRows, findRows, shortMark, type DirectoryFilter } from './fileDirectoryModel'
import { nextDifferenceLimit } from './fileCompareModel'
import type { FileReview } from './fileCompareReview'
import { fileBoundary } from './fileDifferences'
import { Icon } from './Icons'
import type { Work } from './native'
import './file-directory.css'

const pageSize = 10
const filters = { all: '全部', pending: '待核对', kept: '已保留' } as const

interface Props {
  work: Work
  result: FileCompareInputs
  review: FileReview
  close: (index?: number) => void
}

export function FileCompareDirectory({ work, result, review, close }: Props) {
  const title = useId()
  const hint = useId()
  const dialog = useRef<HTMLDialogElement>(null)
  const search = useRef<HTMLInputElement>(null)
  const list = useRef<HTMLDivElement>(null)
  const composing = useRef(false)
  const focusRow = useRef<number | undefined>(undefined)
  const selected = review.inspecting ?? review.index
  const [query, setQuery] = useState('')
  const [filter, setFilter] = useState<DirectoryFilter>('all')
  const [page, setPage] = useState(() => Math.floor(Math.max(0, selected) / pageSize))
  const { source, reference, ranges } = result
  const rows = useMemo(() => directoryRows(result, work), [result, work])
  const matches = useMemo(() => findRows(result, rows, review.kept, filter, query),
    [result, rows, review.kept, filter, query])
  const counts = { all: rows.length, pending: rows.length - review.kept.size, kept: review.kept.size }
  const pages = Math.ceil(matches.length / pageSize)
  const start = page * pageSize
  const left = useMemo(() => fileBoundary(source.text), [source.text])
  const right = useMemo(() => fileBoundary(reference.text), [reference.text])
  const group = nextDifferenceLimit(result) ? '合并段，返回对照可展开后续' : '合并段，请分章核对'
  const buttons = () => list.current?.querySelectorAll<HTMLButtonElement>('button')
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

  function go(position: number) {
    if (position < 0 || position >= matches.length) return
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
  function keydown(event: KeyboardEvent<HTMLDialogElement>) {
    const { key, target } = event
    if (composing.current || event.nativeEvent.isComposing || event.keyCode === 229) return
    if ((event.ctrlKey || event.metaKey) && key.toLowerCase() === 'f') {
      event.preventDefault()
      search.current?.focus()
      search.current?.select()
      return
    }
    if (event.ctrlKey || event.altKey || event.metaKey) return
    if (key === 'Escape' || key === 'Enter' || (key === ' ' && target !== search.current)) {
      if (event.repeat) { event.preventDefault(); return }
      if (key === 'Escape') { event.preventDefault(); close() }
      if (key === 'Enter' && target === search.current) {
        event.preventDefault()
        if (matches[start]) close(matches[start].index)
      }
      return
    }
    if (key === 'PageDown' || key === 'PageUp') {
      event.preventDefault()
      go(start + (key === 'PageDown' ? pageSize : -pageSize))
    } else if ((key === 'ArrowDown' || key === 'ArrowUp') && target instanceof HTMLElement) {
      if (target === search.current || list.current?.contains(target)) {
        event.preventDefault()
        const offset = Number(target.dataset.row)
        if (target === search.current) go(key === 'ArrowDown' ? start : Math.min(start + pageSize, matches.length) - 1)
        else go(start + offset + (key === 'ArrowDown' ? 1 : -1))
      }
    }
  }

  return <dialog ref={dialog} className="compare-directory" aria-labelledby={title} aria-describedby={hint}
    onKeyDownCapture={keydown} onCancel={event => { event.preventDefault(); if (!composing.current) close() }}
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
        <p id={hint}>{result.truncated ? '末段已合并，暂不查找其中的文字。' : '按对照顺序编号，重新对照后编号可能变化。'}</p>
      </div>
      <button type="button" onClick={() => close()}>关闭目录</button>
    </header>
    <div className="directory-tools">
      <label><Icon name="search" size={17}/>
        <input type="search" ref={search} aria-label="查找差异" autoComplete="off" spellCheck={false}
          placeholder="改动文字、章名或 #编号" value={query} maxLength={256}
          onChange={event => { setQuery(event.target.value); reset() }}/>
      </label>
      <div role="group" aria-label="筛选状态">
        {(Object.keys(filters) as DirectoryFilter[]).map(key =>
          <button type="button" key={key} aria-pressed={key === filter} aria-label={filters[key]}
            onClick={() => { setFilter(key); reset() }}>{filters[key]} {counts[key]}</button>)}
      </div>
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
        return <button key={index} type="button" className="directory-row" data-row={offset}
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
      {!matches.length && <div className="compare-center">
        <Icon name="search" size={27}/>
        <h3>没有符合条件的差异</h3>
        <p>可切换筛选条件，或用 # 加编号查找。</p>
      </div>}
    </div>
    <footer>
      <span role="status">找到 {matches.length} 处{pages > 0 && ' · 第 ' + (page + 1) + ' / ' + pages + ' 页'}</span>
      <button type="button" disabled={!page} onClick={() => go(start - pageSize)}>上一页</button>
      <button type="button" disabled={page + 1 >= pages} onClick={() => go(start + pageSize)}>下一页</button>
    </footer>
  </dialog>
}
