import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { Work } from './native'
import { Dialog } from './UI'
import { editorText } from './lineEndings'
import { createWorkSearch, isWorkSearchCurrent, resolveSearchHit, type WorkReplacementTarget,
  type WorkSearchHit, type WorkSearchPage, type WorkSearchSnapshot, type WorkSearchCount } from './workSearch'
import { isSelected, replacementTargets, selectedInChapter, selectHits, type WorkSelection } from './workSearchSelection'
import { ChapterScope, HitPreview } from './workSearchPreview'
import './work-search.css'

type Props = {
  work: Work
  onClose: () => void
  onLocate: (chapterId: string, start: number, end: number) => void
  onReplace: (snapshot: WorkSearchSnapshot, replacement: string, targets: WorkReplacementTarget[]) => Promise<void>
}
interface Review {
  targets: WorkReplacementTarget[]
  total: number
  unseen: number
  partial: boolean
}
interface Viewed {
  pages: Set<number>
  chapters: Map<string, number>
  total: number
}
const PAGE = 30
type Destination = 'query' | 'review' | 'results' | 'back'
const emptyView = (): Viewed => ({ pages: new Set(), chapters: new Map(), total: 0 })

function recordPage(viewed: Viewed, page: WorkSearchPage): Viewed {
  if (!page.hits.length || viewed.pages.has(page.offset)) return viewed
  const chapters = new Map(viewed.chapters)
  for (const hit of page.hits) chapters.set(hit.chapterId, (chapters.get(hit.chapterId) ?? 0) + 1)
  return { pages: new Set(viewed.pages).add(page.offset), chapters, total: viewed.total + page.hits.length }
}

export function WorkSearchDialog({work, onClose, onLocate, onReplace}: Props) {
  const [query, setQuery] = useState('')
  const [replacement, setReplacement] = useState('')
  const [snapshot, setSnapshot] = useState<WorkSearchSnapshot | null>(null)
  const [page, setPage] = useState<WorkSearchPage | null>(null)
  const [count, setCount] = useState<WorkSearchCount | null>(null)
  const [selection, setSelection] = useState<WorkSelection>(new Map())
  const [viewed, setViewed] = useState<Viewed>(emptyView)
  const [loading, setLoading] = useState(false)
  const [saving, setSaving] = useState(false)
  const [review, setReview] = useState<Review | null>(null)
  const [reviewPage, setReviewPage] = useState<WorkSearchPage | null>(null)
  const [consent, setConsent] = useState(false)
  const [error, setError] = useState('')
  const [message, setMessage] = useState('')
  const worker = useRef<Worker | null>(null)
  const token = useRef(0)
  const pending = useRef<{id: string; offset: number; reviewTotal?: number} | null>(null)
  const composing = useRef(false)
  const locked = useRef(false)
  const queryInput = useRef<HTMLTextAreaElement>(null)
  const reviewButton = useRef<HTMLButtonElement>(null)
  const summary = useRef<HTMLElement>(null)
  const results = useRef<HTMLDivElement>(null)
  const nextFocus = useRef<{to: Destination; from: Element | null} | null>(null)
  const scroll = useRef(0)
  const stale = !!snapshot && !isWorkSearchCurrent(work, snapshot)
  const active = review ? reviewPage : page
  const total = review?.total ?? count?.total ?? 0
  const disabled = saving || stale || loading
  const invalid = query.length > 4096 ? '查找内容不能超过 4096 个字符。' : replacement.length > 2000 ? '替换内容不能超过 2000 个字符。' : ''
  const same = !!snapshot && snapshot.query === editorText(replacement)
  let selectedCount = 0, selectedChapters = 0, partial = false
  for (const chapter of count?.chapters ?? []) {
    const n = selectedInChapter(selection, chapter.chapterId, chapter.count)
    if (!n) continue
    selectedCount += n
    selectedChapters++
    if (n < chapter.count) partial = true
  }
  const chosen = (hit: WorkSearchHit) => isSelected(selection, hit.chapterId, hit.ordinal)
  const onPage = active?.hits.filter(chosen).length ?? 0

  useEffect(() => () => { token.current++; worker.current?.terminate() }, [])
  useEffect(() => {
    if (stale) {
      token.current++; worker.current?.terminate(); worker.current = null
      scheduleFocus('query')
      setLoading(false); setReview(null); setConsent(false); setSelection(new Map())
    }
  }, [stale])
  useLayoutEffect(() => {
    if (loading || saving) return
    if (results.current && active) results.current.scrollTop = review ? 0 : scroll.current
    const focus = nextFocus.current
    nextFocus.current = null
    // Navigation can remove the initiating control. Leave an intentional
    // focus change alone while waiting for the worker or a native receipt.
    const current = document.activeElement
    if (!focus || composing.current || current && current !== focus.from && current !== document.body &&
        !(current instanceof HTMLDialogElement) && !current.matches(':disabled')) return
    const target = focus.to === 'review' ? summary : focus.to === 'results' ? results :
      focus.to === 'back' && !reviewButton.current?.disabled ? reviewButton : queryInput
    target.current?.focus()
  }, [active, loading, review, saving])

  function scheduleFocus(to: Destination) {
    nextFocus.current = {to, from: document.activeElement}
  }
  function close() {
    if (locked.current || composing.current) return
    token.current++; worker.current?.terminate(); onClose()
  }
  function invalidate() {
    token.current++; worker.current?.terminate(); worker.current = null
    pending.current = null; scroll.current = 0
    nextFocus.current = null
    setSnapshot(null); setPage(null); setCount(null); setSelection(new Map()); setViewed(emptyView())
    setReview(null); setReviewPage(null); setConsent(false); setLoading(false); setError(''); setMessage('')
  }
  function requestPage(offset: number, plan: Review | null = review) {
    if (!worker.current || stale || composing.current || locked.current || loading) return
    const requestId = crypto.randomUUID()
    pending.current = { id: requestId, offset, reviewTotal: plan?.total }
    scheduleFocus(plan && !review ? 'review' : 'results')
    if (!plan) scroll.current = 0
    setLoading(true); setConsent(false)
    worker.current.postMessage({kind: 'page', requestId, options: {offset, limit: PAGE, targets: plan?.targets}})
  }
  function search() {
    if (!query || invalid || composing.current || locked.current) return
    invalidate()
    try {
      const captured = createWorkSearch(work, query)
      const generation = token.current
      const instance = new Worker(new URL('./workSearch.worker.ts', import.meta.url), {type: 'module'})
      worker.current = instance
      setSnapshot(captured); setLoading(true)
      const firstId = generation + ':first'
      const countId = generation + ':count'
      pending.current = { id: firstId, offset: 0 }
      instance.onmessage = (event: MessageEvent<{requestId: string; page?: WorkSearchPage; count?: WorkSearchCount; error?: string}>) => {
        if (generation !== token.current) return
        const reply = event.data
        const current = pending.current
        if (reply.requestId !== countId && reply.requestId !== current?.id) return
        if (reply.error) { invalidate(); setError(reply.error); return }
        if (reply.count && reply.requestId === countId) { setCount(reply.count); return }
        if (!current) return
        const received = reply.page
        if (!received || received.offset !== current.offset || current.reviewTotal !== undefined &&
            received.hits.length !== Math.min(PAGE, current.reviewTotal - current.offset)) {
          invalidate(); setError('预览与所选范围不符，请重新查找。'); return
        }
        pending.current = null
        if (current.reviewTotal !== undefined) setReviewPage(received)
        else {
          setPage(received)
          setViewed(old => recordPage(old, received))
        }
        setLoading(false)
      }
      instance.onerror = () => {
        if (generation === token.current) { invalidate(); setError('查找线程不可用，请重新查找。') }
        instance.terminate()
      }
      instance.postMessage({kind: 'snapshot', requestId: firstId, snapshot: captured, options: {limit: PAGE}})
      instance.postMessage({kind: 'count', requestId: countId})
    } catch (e) { invalidate(); setError(e instanceof Error ? e.message : '无法开始查找。') }
  }
  function beginReview() {
    if (!snapshot || !count || !selectedCount || disabled || !worker.current || composing.current || same || invalid) return
    try {
      const targets = replacementTargets(count, selection)
      // Individual inclusions and exclusions are chosen on an opened page.
      // Only a chapter-wide default can include matches on unopened pages.
      const unseen = targets.reduce((n, target) => target.selection?.mode === 'include' ? n
        : n + (target.selection?.total ?? target.count) - (viewed.chapters.get(target.chapterId) ?? 0), 0)
      const plan = { targets, total: selectedCount, unseen, partial }
      scroll.current = results.current?.scrollTop ?? 0
      setError(''); setReview(plan); setReviewPage(null)
      requestPage(0, plan)
    } catch (e) { setError(e instanceof Error ? e.message : '无法预览所选命中。') }
  }
  function back() {
    pending.current = null
    scheduleFocus('back')
    setReview(null); setReviewPage(null); setConsent(false); setLoading(false)
  }
  function locate(hit: WorkSearchHit) {
    if (!snapshot || composing.current || disabled) return
    try { const target = resolveSearchHit(work, snapshot, hit); onLocate(target.chapterId, target.start, target.end); close() }
    catch (e) { setError(e instanceof Error ? e.message : '无法定位。') }
  }
  async function replace() {
    if (!snapshot || disabled || !consent || !review || !reviewPage?.hits.length || locked.current || composing.current) return
    locked.current = true; setSaving(true); setError('')
    try {
      await onReplace(snapshot, editorText(replacement), review.targets)
      invalidate(); scheduleFocus('query'); setMessage('替换完成，请重新查找核对。')
    } catch (e) {
      setError(e instanceof Error ? e.message : '替换失败，请核对正文和版本记录后重试。')
      back()
    } finally { locked.current = false; setSaving(false) }
  }

  return <Dialog title="跨章节查找与替换" close={close} busy={saving} error={error}>
    <div className="work-search" aria-busy={loading || saving} onCompositionStart={() => { composing.current = true }}
      onCompositionEnd={() => { composing.current = false }} onPointerDownCapture={e => {
        if (composing.current && (e.target as Element).closest('button,input,label')) e.preventDefault()
      }} onClickCapture={e => {
        if (composing.current && (e.target as Element).closest('button,input,label')) { e.preventDefault(); e.stopPropagation() }
      }} onKeyDownCapture={e => {
        if (composing.current || e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) {
          e.stopPropagation()
          if (e.key === 'Escape' || !(e.target instanceof HTMLTextAreaElement)) e.preventDefault()
          return
        }
        if (e.key === 'Enter' && e.ctrlKey && e.target instanceof HTMLTextAreaElement) {
          e.preventDefault(); if (!e.repeat) search()
        }
      }}>
      {!review && <>
        <div className="work-search-fields">
          <label>查找内容<textarea ref={queryInput} data-initial aria-label="跨章查找内容" rows={2} value={query} disabled={saving}
            onChange={e => { invalidate(); setQuery(e.target.value) }} placeholder="输入精确查找的文字，可包含换行"/></label>
          <label>替换为<textarea aria-label="跨章替换内容" rows={2} value={replacement} disabled={saving}
            onChange={e => { setError(''); setMessage(''); setReplacement(e.target.value) }} placeholder="留空表示删除命中文字"/></label>
        </div>
        <div className="work-search-toolbar">
          <span className="form-hint">精确匹配，区分大小写，跳过已归档章节。按 Ctrl+Enter 查找。</span>
          <button type="button" className="primary" disabled={!query || !!invalid || saving} onClick={search}>查找并预览</button>
        </div>
        {invalid && <p className="danger" role="alert">{invalid}</p>}
        {same && <p className="form-hint">替换前后的内容相同，请修改替换内容。</p>}
        <p role="status" className="work-search-status">{message || (snapshot ? count
          ? '共 ' + count.total + ' 处，' + count.chapters.length + ' 章；已查看 ' + viewed.pages.size + ' 页、' + viewed.total + ' 处。'
          : '正在统计全部命中与章节…' : '输入查找内容后开始，所有替换先预览。')}</p>
        {snapshot && count && count.total > 0 && <ChapterScope snapshot={snapshot} count={count} selection={selection}
          change={setSelection} disabled={disabled} selectedCount={selectedCount} selectedChapters={selectedChapters}/>}
      </>}
      {stale && <p className="danger" role="alert">正文或章节已变化，请重新查找并预览。</p>}
      {review && count && <section className="work-search-confirm" ref={summary} tabIndex={-1} aria-label="确认批量替换">
        <strong>仅预览已选命中</strong>
        <p>将{replacement ? '替换' : '删除'} {review.targets.length} 章中的 {review.total} 处，保留其余 {count.total - review.total} 处。
          {review.unseen > 0 && <>初次预览中有 {review.unseen} 处所选结果所在的页面尚未打开。</>}</p>
        <p>每个改动章节都将创建“批量替换前”保护版本。新换行沿用各章首个换行格式，无换行章节使用 LF。</p>
      </section>}
      {active && total > 0 && <div className="work-search-toolbar work-search-range">
        <span role="status">{loading ? '正在加载…' : <>第 {active.offset + 1}–{active.offset + active.hits.length} 处 / 共 {total} 处
          {!review && <> · 本页已选 {onPage} 处</>}</>}</span>
        {!review && <>
          <button type="button" disabled={disabled || onPage === active.hits.length} onClick={() => setSelection(selectHits(selection, active.hits, true))}>选择本页</button>
          <button type="button" disabled={disabled || !onPage} onClick={() => setSelection(selectHits(selection, active.hits, false))}>清空本页</button>
        </>}
      </div>}
      {snapshot && <div className="work-search-results" ref={results} tabIndex={0} role="region" aria-label="查找和替换预览">
        {loading && <p role="status">正在查找…</p>}
        {!loading && active?.hits.length === 0 && <p>没有匹配的正文。</p>}
        {!loading && active?.hits.map(hit => <HitPreview key={hit.chapterId + ':' + hit.rawStart}
          hit={hit} replacement={editorText(replacement)} selected={chosen(hit)} disabled={disabled}
          choose={review ? undefined : checked => setSelection(selectHits(selection, [hit], checked))}
          locate={() => locate(hit)}/>)}
      </div>}
      {active && <nav className="work-search-toolbar" aria-label="结果分页">
        <button type="button" disabled={disabled || active.offset === 0} onClick={() => requestPage(Math.max(0, active.offset - PAGE))}>上一页</button>
        <span>第 {Math.floor(active.offset / PAGE) + 1} 页{count ? ' / ' + Math.max(1, Math.ceil(total / PAGE)) : ''}</span>
        <button type="button" disabled={disabled || active.nextOffset === null} onClick={() => requestPage(active.nextOffset!)}>下一页</button>
      </nav>}
      {review ? <div className="work-search-consent">
        <label><input type="checkbox" checked={consent} disabled={disabled || !reviewPage} onChange={e => setConsent(e.target.checked)}/>
          {review.partial ? '我确认只处理已选中的命中，保留未选中的原文。' : '我确认替换所选章节的全部命中，包括未查看的结果。'}</label>
        <div className="actions">
          <button type="button" disabled={saving} onClick={back}>返回预览</button>
          <button type="button" className="primary" disabled={!consent || disabled || !reviewPage} onClick={() => { void replace() }}>确认替换 {review.total} 处</button>
        </div>
      </div> : <div className="actions">
        {!!selectedCount && <span>已选 {selectedChapters} 章 / {selectedCount} 处</span>}
        <button type="button" disabled={saving} onClick={close}>关闭</button>
        <button ref={reviewButton} type="button" className="primary" disabled={!snapshot || !count || !selectedCount || disabled || !!invalid || same}
          onClick={beginReview}>{partial ? '替换所选命中…' : '替换所选章节…'}</button>
      </div>}
    </div>
  </Dialog>
}
