import { useEffect, useRef, useState } from 'react'
import type { Work } from './native'
import { Dialog } from './UI'
import { editorText } from './lineEndings'
import { createWorkSearch, isWorkSearchCurrent, resolveSearchHit, type WorkSearchPage, type WorkSearchSnapshot, type WorkSearchCount } from './workSearch'
import './work-search.css'

type Props = {
  work: Work
  onClose: () => void
  onLocate: (chapterId: string, start: number, end: number) => void
  onReplace: (snapshot: WorkSearchSnapshot, replacement: string, targets: WorkSearchCount['chapters']) => Promise<void>
}
type Count = {total: number; chapters: {chapterId: string; count: number}[]}
const PAGE = 30

export function WorkSearchDialog({work, onClose, onLocate, onReplace}: Props) {
  const [query, setQuery] = useState('')
  const [replacement, setReplacement] = useState('')
  const [snapshot, setSnapshot] = useState<WorkSearchSnapshot | null>(null)
  const [page, setPage] = useState<WorkSearchPage | null>(null)
  const [count, setCount] = useState<Count | null>(null)
  const [selected, setSelected] = useState<string[]>([])
  const [viewed, setViewed] = useState<Set<number>>(new Set())
  const [loading, setLoading] = useState(false)
  const [saving, setSaving] = useState(false)
  const [confirm, setConfirm] = useState(false)
  const [consent, setConsent] = useState(false)
  const [error, setError] = useState('')
  const [message, setMessage] = useState('')
  const worker = useRef<Worker | null>(null)
  const token = useRef(0)
  const pending = useRef('')
  const composing = useRef(false)
  const locked = useRef(false)
  const results = useRef<HTMLDivElement>(null)
  const stale = !!snapshot && !isWorkSearchCurrent(work, snapshot)
  const selectedCount = count?.chapters.reduce((n, c) => n + (selected.includes(c.chapterId) ? c.count : 0), 0) ?? 0
  const seenHits = count ? [...viewed].reduce((n, offset) => n + Math.min(PAGE, count.total - offset), 0) : 0
  const invalid = query.length > 4096 ? '查找内容不能超过 4096 个字符。' : replacement.length > 2000 ? '替换内容不能超过 2000 个字符。' : ''

  useEffect(() => () => { token.current++; worker.current?.terminate() }, [])
  useEffect(() => {
    if (stale) {
      token.current++; worker.current?.terminate(); worker.current = null
      setLoading(false); setConfirm(false); setConsent(false)
    }
  }, [stale])

  function close() {
    if (locked.current || composing.current) return
    token.current++; worker.current?.terminate(); onClose()
  }
  function invalidate() {
    token.current++; worker.current?.terminate(); worker.current = null
    setSnapshot(null); setPage(null); setCount(null); setSelected([]); setViewed(new Set())
    setConfirm(false); setConsent(false); setLoading(false); setError(''); setMessage('')
  }
  function requestPage(offset: number) {
    if (!worker.current || stale || composing.current || locked.current) return
    const requestId = `${token.current}:page:${offset}`
    pending.current = requestId
    setLoading(true); setConfirm(false); setConsent(false)
    worker.current.postMessage({kind: 'page', requestId, options: {offset, limit: PAGE}})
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
      const firstId = `${generation}:first`
      pending.current = firstId
      instance.onmessage = (event: MessageEvent<{requestId: string; page?: WorkSearchPage; count?: Count; error?: string}>) => {
        if (generation !== token.current) return
        const reply = event.data
        if (reply.error) { setError(reply.error); setLoading(false); return }
        if (reply.count) { setCount(reply.count); return }
        if (!reply.page || reply.requestId !== pending.current) return
        setPage(reply.page); setLoading(false)
        setViewed(old => new Set(old).add(reply.page!.offset))
        results.current?.scrollTo({top: 0})
      }
      instance.onerror = () => {
        if (generation === token.current) { setError('查找线程不可用，请重新查找。'); setLoading(false) }
        instance.terminate()
      }
      instance.postMessage({kind: 'snapshot', requestId: firstId, snapshot: captured, options: {limit: PAGE}})
      instance.postMessage({kind: 'count', requestId: `${generation}:count`})
    } catch (e) { setError(e instanceof Error ? e.message : '无法开始查找。'); setLoading(false) }
  }
  async function replace() {
    if (!snapshot || stale || !consent || !confirm || !selectedCount || locked.current || composing.current) return
    locked.current = true; setSaving(true); setError('')
    try {
      const targets = count!.chapters.filter(c => selected.includes(c.chapterId))
      await onReplace(snapshot, editorText(replacement), targets)
      invalidate(); setMessage('替换完成，请重新查找核对。')
    } catch (e) {
      setError(e instanceof Error ? e.message : '替换失败，请核对正文和版本记录后重试。')
      setConfirm(false); setConsent(false)
    } finally { locked.current = false; setSaving(false) }
  }

  return <Dialog title="跨章节查找与替换" close={close} busy={saving} error={error}>
    <div className="work-search" aria-busy={loading || saving} onCompositionStart={() => { composing.current = true }}
      onCompositionEnd={() => { composing.current = false }} onPointerDownCapture={e => {
        if (composing.current && (e.target as HTMLElement).closest('button')) e.preventDefault()
      }} onKeyDown={e => {
        if (composing.current || e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) { e.stopPropagation(); return }
        if (e.key === 'Enter' && e.target instanceof HTMLInputElement && e.target.type !== 'checkbox') {
          e.preventDefault(); if (!e.repeat) search()
        }
      }}>
      <div className="work-search-fields">
        <label>查找内容<textarea aria-label="跨章查找内容" rows={2} value={query} disabled={saving}
          onChange={e => { invalidate(); setQuery(e.target.value) }} placeholder="输入精确查找的文字，可包含换行"/></label>
        <label>替换为<textarea aria-label="跨章替换内容" rows={2} value={replacement} disabled={saving}
          onChange={e => { invalidate(); setReplacement(e.target.value) }} placeholder="留空表示删除命中文字"/></label>
      </div>
      <div className="work-search-toolbar">
        <span className="form-hint">精确字面匹配，区分大小写；不含已归档章节。</span>
        <button type="button" className="primary" disabled={!query || !!invalid || saving} onClick={search}>查找并预览</button>
      </div>
      {invalid && <p className="danger" role="alert">{invalid}</p>}
      {stale && <p className="danger" role="alert">正文或章节已变化，请重新查找并预览。</p>}
      <p role="status" className="work-search-status">{message || (snapshot ? count
        ? `共 ${count.total} 处，${count.chapters.length} 章；已查看 ${viewed.size} 页、${seenHits} 处。`
        : '正在统计全部命中与章节…' : '输入查找内容后开始，所有替换先预览。')}</p>
      {count && count.total > 0 && <fieldset className="work-search-scope" disabled={saving || stale}>
        <legend>替换章节范围（已选 {selected.length} 章 / {selectedCount} 处）</legend>
        <div className="work-search-toolbar">
          <button type="button" onClick={() => { setSelected(count.chapters.map(c => c.chapterId)); setConfirm(false); setConsent(false) }}>选择全部命中章节</button>
          <button type="button" onClick={() => { setSelected([]); setConfirm(false); setConsent(false) }}>清空选择</button>
        </div>
        <div className="work-search-chapters">{count.chapters.map(c => <label key={c.chapterId}>
          <input type="checkbox" checked={selected.includes(c.chapterId)} onChange={e => {
            setSelected(ids => e.target.checked ? [...ids, c.chapterId] : ids.filter(id => id !== c.chapterId))
            setConfirm(false); setConsent(false)
          }}/><span>{snapshot?.chapters.find(ch => ch.id === c.chapterId)?.title}</span><small>{c.count} 处</small>
        </label>)}</div>
      </fieldset>}
      <div className="work-search-results" ref={results} tabIndex={0} aria-label="查找和替换预览">
        {loading && <p role="status">正在查找…</p>}
        {!loading && page?.hits.length === 0 && <p>没有匹配的正文。</p>}
        {!loading && page?.hits.map(hit => <article key={`${hit.chapterId}:${hit.rawStart}`}>
          <header><strong>{hit.chapterTitle}</strong><span>第 {hit.line} 行 · 第 {hit.column} 列</span>
            <button type="button" disabled={saving || stale} onClick={() => {
              if (!snapshot || composing.current) return
              try { const target = resolveSearchHit(work, snapshot, hit); onLocate(target.chapterId, target.start, target.end); close() }
              catch (e) { setError(e instanceof Error ? e.message : '无法定位。') }
            }}>定位正文</button></header>
          <p><small>原文</small>{hit.before}<mark>{hit.match}</mark>{hit.after}</p>
          <p><small>替换后</small>{hit.before}<ins>{editorText(replacement) || <em>删除</em>}</ins>{hit.after}</p>
        </article>)}
      </div>
      {page && <nav className="work-search-toolbar" aria-label="结果分页">
        <button type="button" disabled={loading || saving || stale || page.offset === 0} onClick={() => requestPage(Math.max(0, page.offset - PAGE))}>上一页</button>
        <span>第 {Math.floor(page.offset / PAGE) + 1} 页{count ? ` / ${Math.max(1, Math.ceil(count.total / PAGE))}` : ''}</span>
        <button type="button" disabled={loading || saving || stale || page.nextOffset === null} onClick={() => requestPage(page.nextOffset!)}>下一页</button>
      </nav>}
      {confirm && <section className="work-search-confirm" aria-label="确认批量替换">
        <p>将替换所选 {selected.length} 章中的全部 {selectedCount} 处。全作品已查看 {viewed.size} 页、{seenHits} 处，尚未查看 {Math.max(0, (count?.total ?? 0) - seenHits)} 处。</p>
        <p>替换前将创建保护版本。未命中的原文和换行保留；新换行沿用各章首个换行格式，无换行章节使用 LF。</p>
        <label><input type="checkbox" checked={consent} disabled={saving || stale} onChange={e => setConsent(e.target.checked)}/>我确认替换所选章节的全部命中，包括未查看的结果。</label>
        <div className="actions"><button type="button" disabled={saving} onClick={() => { setConfirm(false); setConsent(false) }}>返回预览</button>
          <button type="button" className="primary" disabled={!consent || saving || stale} onClick={() => { void replace() }}>确认替换 {selectedCount} 处</button></div>
      </section>}
      <div className="actions"><button type="button" disabled={saving} onClick={close}>关闭</button>
        <button type="button" disabled={!snapshot || !count || !selectedCount || loading || saving || stale || !!invalid || confirm}
          onClick={() => { if (!composing.current) { setConfirm(true); setConsent(false) } }}>替换所选章节…</button></div>
    </div>
  </Dialog>
}
