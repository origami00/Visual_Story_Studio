import { useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from 'react'
import { Icon } from './Icons'
import { HISTORY_PAGE_UNITS as pageSize, type DiffPart, type DiffResult, type DiffRow } from './historyDiff'
import {PlainComparison, type CompareProps} from './PlainComparison'
import './history-compare.css'

type Side = 'left' | 'right'
type Piece = { left: string; right: string; change?: number }
type PageRow = { source: number; kind: DiffRow['kind']; pieces: Piece[] }
type Page = PageRow[]
type Model = { pages: Page[]; changePages: number[] }
type WorkerReply = DiffResult | { error: string }
const sides = ['left', 'right'] as const
const rowNames = { equal: '', change: '修改', insert: '新增', delete: '删除' }
const rowMarks = { equal: '', change: '改', insert: '增', delete: '删' }

// Offsets within the shared text identify the same edit on both sides, even if
// a one-sided insertion split an unchanged run in only one of the two streams.
function editOffsets(parts: DiffPart[]) {
  const edits = new Map<number, string>()
  let position = 0
  for (const part of parts) {
    if (part.changed) edits.set(position, (edits.get(position) ?? '') + part.text)
    else position += part.text.length
  }
  return edits
}

const graphemes = typeof Intl.Segmenter === 'function' ? new Intl.Segmenter(undefined, { granularity: 'grapheme' }) : undefined

function pageBoundary(text: string) {
  let segments: Intl.Segments | undefined
  const simple = (at:number) => /^[\x20-\x7e\u3400-\u9fff]{2}$/.test(text.slice(at - 1, at + 1))
  function cut(from: number, limit: number, takeFirstGlyph: boolean) {
    const end = Math.min(text.length, from + limit)
    if (end === text.length || simple(end)) return end
    // Lazily index this run once and query just the page seams. A fixed
    // surrounding slice can begin inside a joined glyph or regional-indicator
    // chain, which changes where Unicode says the next boundary is.
    const region = graphemes && (segments ??= graphemes.segment(text)).containing(end)
    if (region) {
      if (region.index > from) return region.index
      // A whole glyph may exceed a fresh page or a proportional target, but
      // never overflow the unused bottom of a partially filled page.
      return takeFirstGlyph ? region.index + region.segment.length : from
    }
    // On older runtimes without segment data never guess a Unicode seam.
    let seam = end
    while (seam > from && !simple(seam)) seam--
    if (seam > from || !takeFirstGlyph) return seam
    seam = end
    while (seam < text.length && !simple(seam)) seam++
    return seam
  }

  // Index at most one trailing grapheme per remaining page, not the entire
  // manuscript. A long glyph at the end can skew a UTF-16 proportion enough
  // to use up a short draft while the other column still has pages to show.
  const tail = [text.length]
  return (from: number, limit: number, reserve = 0) => {
    if (!reserve) return cut(from, limit, limit === pageSize)
    while (tail.length <= reserve && tail.at(-1)! > 0) {
      tail.push(cut(0, tail.at(-1)! - 1, false))
    }
    const latest = tail[reserve] ?? 0
    if (latest <= from) return cut(from, 1, true)
    return Math.min(latest, cut(from, limit, true))
  }
}

// A CRLF or a joined glyph can add a page even at an exact multiple of
// pageSize. Count real seams once per replacement, without scanning each glyph.
function pagesAfter(from: number, length: number, cut: ReturnType<typeof pageBoundary>) {
  let count = 0
  while (from < length) {
    from = cut(from, pageSize)
    count++
  }
  return count
}

// Index worker runs by length. Only the open page is formatted and mounted.
// Budget both characters and nodes: pasted sheets and long unbroken prose
// have very different layout costs. Retain all source text across pages.
export function paginateHistoryDiff(rows: DiffRow[]): Model {
  const pages: Page[] = [[]]
  const changePages: number[] = []
  let room = pageSize
  let pieces = 0

  rows.forEach((row, source) => {
    function append(left: string, right: string, change?: number) {
      let l = 0
      let r = 0
      const leftCut = pageBoundary(left)
      const rightCut = change === undefined ? leftCut : pageBoundary(right)
      let remainingPages: number | undefined
      while (l < left.length || r < right.length) {
        if (room < 2 || pieces >= 96) {
          pages.push([])
          room = pageSize
          pieces = 0
        }
        let leftEnd = leftCut(l, room)
        let rightEnd = change === undefined ? leftEnd : rightCut(r, room)
        if (change !== undefined && l < left.length && r < right.length) {
          // If a glyph doesn't fit the remainder, start this replacement on
          // the next page together. A fresh page always takes a whole glyph.
          if (leftEnd === l || rightEnd === r) { room = 0; continue }
          // Advance both drafts by the smaller fraction that fits. Recheck
          // the shortened cut on its own grapheme boundaries, including CRLF.
          // A single indivisible glyph must still make progress.
          const a = left.length - l, b = right.length - r
          const leftBudget = Math.max(1, Math.floor((rightEnd - r) * a / b))
          const rightBudget = Math.max(1, Math.floor((leftEnd - l) * b / a))
          if (leftEnd < left.length || rightEnd < right.length) {
            remainingPages ??= Math.max(pagesAfter(leftEnd, left.length, leftCut),
              pagesAfter(rightEnd, right.length, rightCut))
            if (leftBudget < leftEnd - l) leftEnd = leftCut(l, leftBudget, remainingPages)
            else if (rightBudget < rightEnd - r) rightEnd = rightCut(r, rightBudget, remainingPages)
            remainingPages = Math.max(1, remainingPages - 1)
          }
        }
        if (leftEnd === l && rightEnd === r) { room = 0; continue }
        const pageIndex = pages.length - 1
        const page = pages[pageIndex]
        let line = page.at(-1)
        if (!line || line.source !== source) {
          line = { source, kind: row.kind, pieces: [] }
          page.push(line)
        }
        line.pieces.push({ left: left.slice(l, leftEnd), right: right.slice(r, rightEnd), change })
        if (change !== undefined && changePages[change] === undefined) changePages[change] = pageIndex
        room -= Math.max(leftEnd - l, rightEnd - r)
        pieces++
        l = leftEnd
        r = rightEnd
        if (l < left.length || r < right.length) room = 0
      }
    }

    const leftEdits = editOffsets(row.left)
    const rightEdits = editOffsets(row.right)
    const offsets = [...new Set([...leftEdits.keys(), ...rightEdits.keys()])].sort((a, b) => a - b)
    const common = row.left.filter(part => !part.changed && part.text.length)
    let run = 0
    let within = 0
    let consumed = 0
    function appendCommon(until: number) {
      while (run < common.length && consumed < until) {
        const text = common[run].text
        const count = Math.min(text.length - within, until - consumed)
        const slice = text.slice(within, within + count)
        append(slice, slice)
        consumed += count
        within += count
        if (within === text.length) { run++; within = 0 }
      }
    }
    for (const offset of offsets) {
      appendCommon(offset)
      append(leftEdits.get(offset) ?? '', rightEdits.get(offset) ?? '', changePages.length)
    }
    appendCommon(Infinity)
  })
  return { pages, changePages }
}

const whitespaceMarks: Record<string, [string, string]> = {
  ' ': ['·', '空格'], '\t': ['⇥', '制表符'], '\n': ['␊\n', '换行 LF'],
  '\r': ['␍\n', '回车 CR'], '\r\n': ['␍␊\n', '回车换行 CRLF'],
  '\u3000': ['□', '全角空格'], '\u00a0': ['⍽', '不换行空格'],
  '\u2028': ['LS\n', '行分隔符'], '\u2029': ['PS\n', '段落分隔符'],
}

function ChangedText({ text }: { text: string }) {
  if (!text) return <span className="hc-gap" aria-label="此处无文字" title="此处无文字" />
  return text.split(/([\s\u200b\u2060]+)/u).map((run, index) => {
    if (!(index % 2)) return run
    const names = new Map<string, number>()
    const glyphs = run.replace(/\r\n|[\s\u200b\u2060]/gu, token => {
      const code = 'U+' + token.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')
      const [glyph, name] = whitespaceMarks[token] ?? ['⟨' + code + '⟩', code]
      names.set(name, (names.get(name) ?? 0) + 1)
      return glyph
    })
    const label = Array.from(names, ([name, count]) => count > 1 ? name + ' × ' + count : name).join('、')
    return <span className="hc-whitespace" key={index} role="img" aria-label={label} title={label} data-glyphs={glyphs}>
      <span className="hc-raw-space" aria-hidden="true">{run}</span>
    </span>
  })
}

type PaneProps = {
  side: Side; label: string; page: Page; current: number | null
  scrollRef: RefObject<HTMLDivElement | null>; onScroll: () => void
}

function ComparePane({ side, label, page, current, scrollRef, onScroll }: PaneProps) {
  return <section className="hc-pane" data-side={side}>
    <div className="hc-caption"><Icon name="document" size={14} /><b title={label}>{label}</b></div>
    <div className="hc-scroll" data-testid={'history-compare-' + side} role="region"
      aria-label={label + '正文对照，' + (side === 'left' ? '左栏' : '右栏')} tabIndex={0}
      ref={scrollRef} onScroll={onScroll}>
      {page.length ? page.map(row => <div className="hc-row" key={row.source} data-diff-kind={row.kind}>
        <div className="hc-line">
          <span className="hc-kind" aria-label={rowNames[row.kind] || undefined}
            title={rowNames[row.kind]}>{rowMarks[row.kind]}</span>
          <div className="hc-text">{row.pieces.map((part, i) => part.change === undefined ? part[side] :
            <mark key={i} data-change={part.change} data-current={part.change === current || undefined}
              className={'hc-edit' + (part[side] ? '' : ' hc-empty-edit')}>
              <ChangedText text={part[side]} />
            </mark>)}</div>
        </div>
      </div>) : <p className="hc-empty">正文为空</p>}
    </div>
  </section>
}

function CompareReader({ result, leftLabel, rightLabel, synced, setSynced }: {
  result: DiffResult; leftLabel: string; rightLabel: string; synced: boolean; setSynced: (sync: boolean) => void
}) {
  const { pages, changePages } = useMemo(() => paginateHistoryDiff(result.rows), [result])
  const [view, setView] = useState<{ page: number; change: number | null }>(() => ({
    page: changePages[0] ?? 0, change: changePages.length ? 0 : null,
  }))
  const page = pages[view.page]
  const leftScroll = useRef<HTMLDivElement>(null)
  const rightScroll = useRef<HTMLDivElement>(null)
  const silent = useRef(new WeakMap<HTMLDivElement, number>())

  function scrollTo(pane: HTMLDivElement, top: number) {
    pane.scrollTop = top
    silent.current.set(pane, pane.scrollTop)
  }

  function syncScroll(side: Side) {
    const source = (side === 'left' ? leftScroll : rightScroll).current
    const peer = (side === 'left' ? rightScroll : leftScroll).current
    if (!synced || !source || !peer) return
    const expected = silent.current.get(source)
    silent.current.delete(source)
    if (expected !== undefined && Math.abs(source.scrollTop - expected) < 1) return
    if (Math.abs(peer.scrollTop - source.scrollTop) >= 1) scrollTo(peer, source.scrollTop)
  }

  // Independent scroll panes still share a row baseline after text reflows.
  // Read all natural heights before writing to avoid interleaved layout passes.
  useLayoutEffect(() => {
    const left = Array.from(leftScroll.current!.querySelectorAll<HTMLElement>('.hc-line'))
    const right = Array.from(rightScroll.current!.querySelectorAll<HTMLElement>('.hc-line'))
    function align() {
      const heights = left.map((line, i) => Math.max(line.offsetHeight, right[i].offsetHeight))
      heights.forEach((height, i) => {
        left[i].parentElement!.style.minHeight = height + 'px'
        right[i].parentElement!.style.minHeight = height + 'px'
      })
    }
    align()
    const observer = new ResizeObserver(align)
    for (const line of [...left, ...right]) observer.observe(line)
    return () => observer.disconnect()
  }, [page])

  useLayoutEffect(() => {
    for (const pane of [leftScroll.current!, rightScroll.current!]) {
      const mark = pane.querySelector<HTMLElement>('[data-current]')
      if (!mark) { scrollTo(pane, 0); continue }
      // getBoundingClientRect on an inline spanning many lines covers the
      // entire paragraph. Reveal its first line, including mid-paragraph edits.
      const bounds = mark.getClientRects()[0]
      if (bounds) scrollTo(pane, pane.scrollTop + bounds.top - pane.getBoundingClientRect().top - pane.clientHeight * .3)
    }
  }, [view])

  function move(step: number) {
    const count = changePages.length
    if (!count) return
    let next: number
    if (view.change !== null) next = (view.change + step + count) % count
    else {
      const first = changePages.findIndex(index => index >= view.page)
      next = ((first < 0 ? count : first) + (step < 0 ? -1 : 0) + count) % count
    }
    setView({ page: changePages[next], change: next })
  }

  return <div className="hc-reader" onKeyDown={event => {
    if (event.key !== 'F7' || event.ctrlKey || event.altKey || event.metaKey || event.nativeEvent.isComposing) return
    event.preventDefault()
    event.stopPropagation()
    move(event.shiftKey ? -1 : 1)
  }}>
    <div className="hc-toolbar">
      <span className="hc-count" role="status" aria-live="polite" aria-atomic="true">
        {changePages.length ? (view.change === null ? `共 ${changePages.length} 处差异` :
          `差异 ${view.change + 1} / ${changePages.length}`) : '正文一致'}
      </span>
      <div className="hc-nav" role="group" aria-label="差异导航">
        <button type="button" aria-label="上一处差异" title="上一处差异（Shift+F7）" aria-keyshortcuts="Shift+F7"
          disabled={!changePages.length} onClick={() => move(-1)}><Icon name="up" size={15} /></button>
        <button type="button" aria-label="下一处差异" title="下一处差异（F7）" aria-keyshortcuts="F7"
          disabled={!changePages.length} onClick={() => move(1)}><Icon name="down" size={15} /></button>
      </div>
      {result.coarse && <span className="hc-coarse" title="部分内容按整段标记，所有原文均可翻页查看">按段标记</span>}
      <button type="button" className="hc-sync" aria-pressed={synced} aria-label="同步滚动" title="同步滚动" onClick={() => {
        if (!synced) scrollTo(rightScroll.current!, leftScroll.current!.scrollTop)
        setSynced(!synced)
      }}><Icon name="link" size={14} /><span>同步滚动</span></button>
    </div>
    <div className="hc-columns">
      {sides.map(side => <ComparePane key={side} side={side} label={side === 'left' ? leftLabel : rightLabel}
        page={page} current={view.change} scrollRef={side === 'left' ? leftScroll : rightScroll}
        onScroll={() => syncScroll(side)} />)}
    </div>
    {pages.length > 1 && <div className="hc-pages" role="group" aria-label="正文分页">
      <button type="button" aria-label="上一页正文" title="上一页正文" disabled={view.page === 0}
        onClick={() => setView({ page: view.page - 1, change: null })}><Icon name="left" size={14} /></button>
      <span aria-live="polite">第 {view.page + 1} / {pages.length} 页</span>
      <button type="button" aria-label="下一页正文" title="下一页正文" disabled={view.page + 1 === pages.length}
        onClick={() => setView({ page: view.page + 1, change: null })}><Icon name="right" size={14} /></button>
    </div>}
  </div>
}

export function HistoryCompare({ left, right, leftLabel, rightLabel }: CompareProps) {
  const [synced, setSynced] = useState(true)
  const [attempt, retry] = useState(0)
  const [response, setResponse] = useState<{ left: string; right: string; attempt: number; value: WorkerReply } | null>(null)
  const value = response?.left === left && response.right === right && response.attempt === attempt ? response.value : null

  useEffect(() => {
    let active = true
    let worker: Worker | undefined
    function finish(reply: WorkerReply) {
      if (!active) return
      active = false
      worker?.terminate()
      setResponse({ left, right, attempt, value: reply })
    }
    function fail() { finish({ error: '暂时无法比较这两个版本。' }) }
    try {
      worker = new Worker(new URL('./historyDiff.worker.ts', import.meta.url), { type: 'module' })
      worker.onmessage = (event: MessageEvent<WorkerReply>) => finish(event.data)
      worker.onerror = fail
      worker.onmessageerror = fail
      worker.postMessage({ left, right })
    } catch { fail() }
    return () => { active = false; worker?.terminate() }
  }, [left, right, attempt])

  return <section className="history-compare" data-testid="history-compare" aria-label="正文差异对照" aria-busy={!value}>
    {value && !('error' in value) ?
      <CompareReader result={value} leftLabel={leftLabel} rightLabel={rightLabel} synced={synced} setSynced={setSynced} /> :
      value && 'error' in value ?
        <PlainComparison left={left} right={right} leftLabel={leftLabel} rightLabel={rightLabel}
          reason={value.error || '暂时无法比较这两个版本。'} retry={() => retry(n => n+1)}/> :
        <div className="hc-message"><p role="status">正在比较正文…</p></div>}
  </section>
}
