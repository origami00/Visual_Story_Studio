import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { FormEvent, KeyboardEvent, SyntheticEvent } from 'react'
import { Icon } from '../Icons'
import type { Project, Work } from '../native'
import { fieldLabel } from './fieldLabel'
import { mediaTitle } from './MediaIdentity'
import { searchApi } from './native'
import type { SearchApi, SearchCatalog, SearchPage, SearchResolution, SearchScope } from './native'
import type { SearchKind, SearchMode, SearchNavigationTarget, SearchNavigator } from './navigation'
import { available, hitIdentity, pageSize, resumeResults, type SearchResume, type SearchTerms } from './resume'
import { SearchDetail, Snippet } from './SearchDetail'
import { useSearchComposition } from './useSearchComposition'
import './search.css'

export interface ProjectSearchProps extends SearchScope {
  onClose: () => void
  onNavigate: SearchNavigator
  resume?: SearchResume
  onResumeChange?: (value: SearchResume | undefined) => void
  api?: SearchApi
  mode?: SearchMode
  manuscripts?: readonly Work[]
  documents?: Project['manuscriptDocuments']
}

const labels:Record<SearchKind,string>={mapMarker:'地图标记',assetVersion:'固定素材版本',boardCard:'故事板卡片',work:'作品',document:'文档',text:'正文',chapter:'章节',storyNode:'故事骨架',storyEvent:'事件',character:'人物',loreEntity:'设定',world:'世界',timeline:'时间线',settingRule:'设定规则',contentVariant:'正文变体',comment:'书签与批注'}
const errors:Record<string,string>={SEARCH_STALE:'内容已变化，请重新搜索后打开。',SEARCH_TARGET_UNAVAILABLE:'原命中已失效。目标已删除、归档、更新或超出当前范围，请重新搜索。',SEARCH_CANCELLED:'搜索已取消。',SEARCH_INVALID:'无法读取此搜索请求或项目记录，请刷新后重试。',SEARCH_RECORD_LIMIT:'目标超出读取上限，请缩小范围后重试。',SEARCH_REFERENCE_LIMIT:'引用语境超出读取上限，当前无法完整核对。'}
function message(error:unknown){const raw=typeof error==='string'?error:error instanceof Error?error.message:'搜索暂时不可用。';return errors[raw]??raw}

// Work, manuscript and visible chapter numbers help distinguish duplicate
// titles. Display labels never determine a target's identity or destination.
function chapterLabels(page: SearchPage | null, manuscripts?: readonly Work[], documents?: Project['manuscriptDocuments']) {
  const labels = new Map<string, { number?: number; name?: string }>()
  if (!page || !manuscripts) return labels
  const wanted = new Map(page.hits.filter(h => ['chapter', 'text', 'comment'].includes(h.target.kind))
    .map(h => [h.target.context.chapterId, h.target.context]))
  if (!wanted.size) return labels
  const docs = new Map(documents?.map(d => [d.documentId, d]))
  const ids = new Set(Array.from(wanted.values(), c => c.documentId))
  for (const doc of manuscripts) {
    if (!ids.has(doc.documentId)) continue
    const entry = docs.get(doc.documentId)
    let index = 0
    for (const item of doc.chapters) {
      if (item.archived) continue
      index++
      const context = wanted.get(item.id)
      if (context?.documentId !== doc.documentId || context.workId !== doc.id || context.documentRevision !== doc.revision) continue
      labels.set(item.id, {
        number: doc.sectioned ? index : undefined,
        name: entry?.workId === doc.id ? entry.title : undefined,
      })
    }
  }
  return labels
}

const empty: SearchTerms = { text: '', work: '', world: '', kind: '' }

export function ProjectSearch({ projectId, documentId: currentDocument, workId: currentWork, onClose, onNavigate,
  api = searchApi, mode = 'literal', manuscripts, documents, resume, onResumeChange }: ProjectSearchProps) {
  const previous = resume?.projectId === projectId && resume.mode === mode ? resume : undefined
  const documentId = previous?.documentId ?? currentDocument
  const workId = previous?.workId ?? currentWork
  const semantic = mode === 'semantic'
  const [terms, setTerms] = useState(previous?.terms ?? empty)
  const { text, work, world, kind } = terms
  const [catalog, setCatalog] = useState<SearchCatalog | null>(null)
  const [page, setPage] = useState<SearchPage | null>(null)
  const [detail, setDetail] = useState<SearchResolution | null>(null)
  const [busy, setBusy] = useState(!!previous)
  const [canForget, setCanForget] = useState(!!previous)
  const [opening, setOpening] = useState(false)
  const [error, setError] = useState('')
  const [invalid, setInvalid] = useState(false)
  const [status, setStatus] = useState('输入要查找的文字。')
  const chapters = useMemo(() => chapterLabels(page, manuscripts, documents), [page, manuscripts, documents])
  const epoch = useRef(0)
  const request = useRef<string | null>(null)
  const snapshot = useRef<string | null>(null)
  const input = useRef<HTMLInputElement>(null)
  const ime = useSearchComposition()
  const list = useRef<HTMLOListElement>(null)
  const focusAction = useRef(false)
  const focusResult = useRef<number | null>(null)
  const heading = useId()
  const alert = useId()

  function drop() {
    focusResult.current = null
    focusAction.current = false
    const requestId = request.current
    const snapshotId = snapshot.current
    request.current = snapshot.current = null
    if (requestId) void api.cancel(projectId, requestId).catch(() => {})
    if (snapshotId) void api.release(projectId, snapshotId).catch(() => {})
  }
  useEffect(() => {
    let mounted = true
    const run = ++epoch.current
    setPage(null)
    setDetail(null)
    setCatalog(null)
    setTerms(previous?.terms ?? empty)
    setError('')
    setInvalid(false)
    setBusy(!!previous)
    setCanForget(!!previous)
    setOpening(false)
    setStatus(previous ? '正在核对上次搜索的范围…' : '输入要查找的文字。')
    input.current?.focus()
    void api.catalog({ projectId, documentId, workId }).then(data => {
      if (!mounted) return
      setCatalog(data)
      // Changing a filter or cancelling during this read must stop the replay
      // but still allow a new search once its catalog is ready.
      if (!previous || run !== epoch.current) return
      if (!available(previous.terms, data)) {
        setBusy(false)
        setStatus('上次的范围已变化，请重新选择搜索条件。')
        return
      }
      void find(previous.terms, previous)
    }).catch(e => {
      if (!mounted) return
      setBusy(false)
      setError(message(e))
      setStatus('无法核对搜索范围，请关闭后重新打开搜索。')
    })
    return () => { mounted = false; ++epoch.current; drop() }
  }, [projectId, documentId, workId, api, mode, previous])
  useLayoutEffect(() => {
    if (focusResult.current !== null && !opening && !busy) {
      const row = list.current?.querySelectorAll('button')[focusResult.current]
      focusResult.current = null
      if (ime.active()) return
      row?.focus({ preventScroll: true })
      row?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
    }
  }, [page, opening, busy])

  function clearResults() {
    ++epoch.current
    drop()
    setBusy(false)
    setOpening(false)
    setPage(null)
    setDetail(null)
    setInvalid(false)
    setError('')
  }
  function cancel() {
    clearResults()
    onResumeChange?.(undefined)
    setCanForget(false)
    setStatus(busy || page ? '搜索已取消，结果已释放。' : '已清除上次搜索。')
    input.current?.focus()
  }
  function edit(change: Partial<SearchTerms>) {
    const next = { ...terms, ...change }
    if (busy || opening || page) {
      clearResults()
      setStatus('搜索条件已修改，请重新搜索。')
    } else if (catalog && !available(terms, catalog) && available(next, catalog)) {
      setStatus('已选择新的范围，请重新搜索。')
    }
    setTerms(next)
    if (invalid) { setInvalid(false); setError('') }
  }
  function start(event: FormEvent) {
    event.preventDefault()
    if (ime.active(event.nativeEvent) || !catalog || busy || !available(terms, catalog)) return
    const normalized = text.replace(/\r\n?/g, '\n')
    if (!normalized.trim() || normalized.length > 256) {
      setInvalid(true)
      setError('请输入 1–256 个 UTF-16 单位的非空文字。')
      input.current?.focus()
      return
    }
    void find({ ...terms, text: normalized })
  }
  async function find(query: SearchTerms, restore?: SearchResume) {
    drop()
    const run = ++epoch.current
    const requestId = crypto.randomUUID()
    request.current = requestId
    setBusy(true)
    setOpening(false)
    setPage(null)
    setDetail(null)
    setInvalid(false)
    setError('')
    setStatus(restore ? '正在重新搜索并核对上次的命中…' : '正在项目中查找…')
    try {
      const data = await api.search({ mode, projectId, documentId, workId, requestId, text: query.text,
        filterWorkId: query.work || null, worldId: query.world || null, kinds: query.kind ? [query.kind] : [] })
      if (run !== epoch.current) {
        void api.release(projectId, data.snapshotId).catch(() => {})
        return
      }
      snapshot.current = data.snapshotId
      setCatalog(data.catalog)
      if (restore && data.hits.length) {
        const result = await resumeResults(data, restore, api, () => run === epoch.current)
        if (!result || run !== epoch.current) return
        setPage(result.page)
        setDetail(result.detail)
        if (result.detail) {
          focusResult.current = result.index
          setStatus('已核对上次的命中。按 ↑、↓ 继续选择，按 Enter 查看。')
        } else {
          setStatus('上次的命中已变化或不在当前结果中，请重新选择。')
          input.current?.focus()
        }
        return
      }
      setPage(data)
      setStatus(data.hits.length ? '选择结果查看上下文与引用。'
        : data.limited || data.skipped ? '已检查的范围内没有命中，部分内容未能检查。' : '没有找到匹配文字。')
    } catch (e) {
      if (run === epoch.current) { drop(); setError(message(e)); setStatus('搜索未完成。') }
    } finally { if (run === epoch.current) setBusy(false) }
  }

  async function act<T>(operation: () => Promise<T>, done: (value: T) => void | Promise<void>) {
    const run = epoch.current
    if (opening || busy) return
    const previousFocus = document.activeElement
    setOpening(true)
    setInvalid(false)
    setError('')
    try {
      const value = await operation()
      if (run === epoch.current) await done(value)
    } catch (e) {
      if (run !== epoch.current) return
      setError(message(e))
      // The disabled button can blur just before or after the reply. Leave
      // any new focus alone and recover only a lost or pending blur.
      const focused = document.activeElement
      if (!ime.active() && (focused === document.body ||
          focused === previousFocus && focused instanceof HTMLButtonElement && focused.disabled)) input.current?.focus()
    } finally { if (run === epoch.current) setOpening(false) }
  }
  function go(load: () => Promise<SearchNavigationTarget>, intent?: 'origin') {
    // Cancellation and a replacement search invalidate even a late second
    // confirmation inside the writer's save boundary.
    const run = epoch.current
    const confirm = async () => {
      if (run !== epoch.current) throw new Error('搜索已取消。')
      const value = await load()
      if (run !== epoch.current) throw new Error('搜索已取消。')
      return value
    }
    void act(confirm, async target => {
      if (intent === 'origin') return onNavigate(target, confirm, intent)
      await onNavigate(target, confirm)
      // The host closes the dialog as part of a successful transition. Keep
      // only the selected source row, even after following a reference.
      if (page && detail) onResumeChange?.({ projectId, documentId, workId, mode, terms,
        offset: page.offset, identity: hitIdentity(detail.hit) })
    })
  }
  function move(offset: number, last = false) {
    if (!page) return
    void act(() => api.page(projectId, page.snapshotId, offset), data => {
      focusResult.current = last ? data.hits.length - 1 : 0
      setPage(data)
      setDetail(null)
    })
  }
  function resultKey(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    if (!page || event.altKey || event.metaKey || event.ctrlKey || event.shiftKey) return
    const buttons = list.current?.querySelectorAll('button')
    if (!buttons?.length) return
    const last = buttons.length - 1
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? last
      : event.key === 'ArrowDown' ? Math.min(last, index + 1)
      : event.key === 'ArrowUp' ? Math.max(0, index - 1) : null
    if (next === null) return
    event.preventDefault()
    if (event.key === 'ArrowDown' && index === last && page.nextOffset !== null) return move(page.nextOffset)
    if (event.key === 'ArrowUp' && index === 0 && page.offset > 0) return move(page.offset - pageSize, true)
    buttons[next].focus()
  }
  function guardControl(event: SyntheticEvent) {
    if (!ime.active(event.nativeEvent) || !(event.target instanceof Element && event.target.closest('button,select'))) return
    event.preventDefault()
    event.stopPropagation()
  }
  function close() { ++epoch.current; drop(); onClose() }
  const hasHits = !!page?.hits.length

  return <section className={'project-search' + (hasHits ? ' has-results' : '')} aria-labelledby={heading}
    {...ime.capture} onPointerDownCapture={guardControl} onClickCapture={guardControl}
    onKeyDownCapture={event => {
      if (!ime.active(event.nativeEvent)) return
      // Candidate arrows stay with the input. Prevent browser defaults that
      // would submit the form, dismiss the dialog or activate a result.
      event.stopPropagation()
      if (event.key === 'Enter' || event.key === 'Escape' || event.target !== input.current ||
          event.code === 'Enter' || event.code === 'NumpadEnter' || event.code === 'Escape') event.preventDefault()
    }}>
    <header>
      <div>
        <h2 id={heading}><Icon name={semantic ? 'graph' : 'search'} size={19}/>
          {semantic ? '跨作品与世界关系检索' : '项目搜索与引用'}</h2>
        <p>{semantic ? '从名称或原文出发，沿已记录的关系追踪最多两步。' : '精确匹配，每个字段显示首个命中。'}关联世界按设定引用与时间线筛选。</p>
      </div>
      <button type="button" aria-label="关闭搜索" title="关闭搜索" onClick={close}><Icon name="close" size={18}/></button>
    </header>
    <form onSubmit={start}>
      <label className="search-query">查找文字
        <input ref={input} value={text} maxLength={256} placeholder="输入名称或原文" aria-invalid={invalid || undefined}
          onKeyDown={e => {
            if (e.key !== 'ArrowDown' || e.altKey || e.ctrlKey || e.shiftKey || e.metaKey || !hasHits || opening) return
            e.preventDefault()
            list.current?.querySelector('button')?.focus()
          }}
          aria-describedby={invalid ? alert : undefined} onChange={e => edit({ text: e.target.value })}/>
      </label>
      <label>作品<select aria-label="作品" value={work} onChange={e => edit({ work: e.target.value })}>
        <option value="">全部作品</option>
        {work && !catalog?.works.some(w => w.id === work) &&
          <option value={work} disabled>{catalog ? '原作品不可用' : '正在核对作品…'}</option>}
        {catalog?.works.map(w => <option key={w.id} value={w.id}>{w.title}</option>)}
      </select></label>
      <label>类型<select aria-label="类型" value={kind} onChange={e => edit({ kind: e.target.value as SearchKind | '' })}>
        <option value="">全部类型</option>
        {kind && !catalog?.kinds.includes(kind) &&
          <option value={kind} disabled>{catalog ? '原类型不可用' : '正在核对类型…'}</option>}
        {catalog?.kinds.map(k => <option key={k} value={k}>{labels[k]}</option>)}
      </select></label>
      <label>关联世界<select aria-label="关联世界" value={world} onChange={e => edit({ world: e.target.value })}>
        <option value="">全部世界</option>
        {world && !catalog?.worlds.some(w => w.id === world) &&
          <option value={world} disabled>{catalog ? '原世界不可用' : '正在核对世界…'}</option>}
        {catalog?.worlds.map(w => <option key={w.id} value={w.id}>{w.title}</option>)}
      </select></label>
      <button className="search-primary" type="submit" disabled={!catalog || busy || !available(terms, catalog)}>搜索</button>
    </form>
    <div className="search-status">
      <p role="status">{page && <>已捕获 {page.capturedCount} 条结果{page.limited ? '，已达扫描或结果上限' : ''}
        {page.skipped ? '，' + page.skipped + ' 条记录超限或类型暂不支持' : ''}。
        {(page.limited || page.skipped > 0) && '结果不完整，可缩小范围再查找。'}</>}{status}</p>
      {(busy || page || canForget) && <button type="button" onClick={cancel}>
        {busy || page ? '取消并释放' : '清除上次搜索'}
      </button>}
    </div>
    {error && <p id={alert} role="alert">{error}</p>}
    {page && <>
      <div className="search-columns">
        <ol key={page.offset} start={page.offset + 1} aria-label="搜索结果" ref={list} aria-busy={opening}>
          {page.hits.map((hit, index) => {
            const { workId, worldId, screenplayParagraph, chapterId } = hit.target.context
            const chapter = chapterId ? chapters.get(chapterId) : undefined
            return <li key={hit.id}>
              <button type="button" disabled={opening} aria-pressed={detail?.hit.id === hit.id}
                onKeyDown={e => resultKey(e, index)} onClick={e => {
                  focusAction.current = e.detail === 0
                  setDetail(null)
                  void act(() => api.resolve(projectId, page.snapshotId, hit.id), setDetail)
                }}>
                <span className="search-hit-title">{labels[hit.target.kind]} · {mediaTitle(hit.target, hit.title)}</span>
                <span className="search-hit-context">
                  {workId && hit.target.kind !== 'work' && <small>作品：{catalog?.works.find(w => w.id === workId)?.title ?? '当前作品'}</small>}
                  {chapter?.name && <small>文稿：{chapter.name}</small>}
                  {worldId && <small>世界：{catalog?.worlds.find(w => w.id === worldId)?.title ?? '关联世界'}</small>}
                  {chapter?.number && <small>第 {chapter.number} 章</small>}
                  {screenplayParagraph != null && <small>剧本第 {screenplayParagraph} 段</small>}
                  {!hit.evidence && <small>{fieldLabel(hit.field)}</small>}
                </span>
                {hit.evidence ? <span className="search-snippet">关联：{hit.evidence.seed.title} → {hit.evidence.steps.map(step => step.relation).join(' → ')}</span>
                  : <Snippet hit={hit}/>}
              </button>
            </li>
          })}
        </ol>
        {detail && <SearchDetail key={detail.hit.id} detail={detail} catalog={page.catalog} opening={opening}
          resolve={() => api.resolve(projectId, page.snapshotId, detail.hit.id)}
          follow={id => api.follow(projectId, page.snapshotId, detail.hit.id, id)}
          go={go} focusAction={focusAction.current && !ime.active()}
          back={() => list.current?.querySelector<HTMLButtonElement>('[aria-pressed="true"]')?.focus()}/>}
        {!detail && hasHits && <div className="search-placeholder">
          <Icon name="link" size={24}/><p>命中上下文与引用</p>
          <span>点选结果，或从查找框按 ↓ 进入列表，再按 Enter 查看。</span>
        </div>}
      </div>
      <div className="search-footer">
        <nav aria-label="结果分页">
          <button type="button" disabled={opening || page.offset === 0} onClick={() => move(Math.max(0, page.offset - pageSize))}>
            <Icon name="chevronLeft" size={14}/>上一页</button>
          <span>第 {Math.floor(page.offset / pageSize) + 1} 页</span>
          <button type="button" disabled={opening || page.nextOffset === null} onClick={() => page.nextOffset !== null && move(page.nextOffset)}>
            下一页<Icon name="chevronRight" size={14}/></button>
        </nav>
        <button type="button" disabled={opening} onClick={() => go(() => api.origin(projectId, page.snapshotId), 'origin')}>
          返回搜索前的文档</button>
      </div>
    </>}
  </section>
}
