import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { FormEvent, KeyboardEvent } from 'react'
import { Icon } from '../Icons'
import type { Project, Work } from '../native'
import { fieldLabel } from './fieldLabel'
import { mediaTitle } from './MediaIdentity'
import { searchApi } from './native'
import type { SearchApi, SearchCatalog, SearchPage, SearchResolution, SearchScope } from './native'
import type { SearchKind, SearchMode, SearchNavigationTarget, SearchNavigator } from './navigation'
import { SearchDetail, Snippet } from './SearchDetail'
import './search.css'

export interface ProjectSearchProps extends SearchScope {
  onClose: () => void
  onNavigate: SearchNavigator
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

export function ProjectSearch({ projectId, documentId, workId, onClose, onNavigate,
  api = searchApi, mode = 'literal', manuscripts, documents }: ProjectSearchProps) {
  const semantic = mode === 'semantic'
  const [text, setText] = useState('')
  const [work, setWork] = useState('')
  const [world, setWorld] = useState('')
  const [kind, setKind] = useState<SearchKind | ''>('')
  const [catalog, setCatalog] = useState<SearchCatalog | null>(null)
  const [page, setPage] = useState<SearchPage | null>(null)
  const [detail, setDetail] = useState<SearchResolution | null>(null)
  const [busy, setBusy] = useState(false)
  const [opening, setOpening] = useState(false)
  const [error, setError] = useState('')
  const [invalid, setInvalid] = useState(false)
  const [status, setStatus] = useState('输入要查找的文字。')
  const chapters = useMemo(() => chapterLabels(page, manuscripts, documents), [page, manuscripts, documents])
  const epoch = useRef(0)
  const request = useRef<string | null>(null)
  const snapshot = useRef<string | null>(null)
  const input = useRef<HTMLInputElement>(null)
  const list = useRef<HTMLOListElement>(null)
  const focusAction = useRef(false)
  const focusResults = useRef(false)
  const heading = useId()
  const alert = useId()

  function drop() {
    const requestId = request.current
    const snapshotId = snapshot.current
    request.current = snapshot.current = null
    if (requestId) void api.cancel(projectId, requestId).catch(() => {})
    if (snapshotId) void api.release(projectId, snapshotId).catch(() => {})
  }
  useEffect(() => {
    const run = ++epoch.current
    setPage(null)
    setDetail(null)
    setCatalog(null)
    setText('')
    setWork('')
    setWorld('')
    setKind('')
    setError('')
    setInvalid(false)
    setBusy(false)
    setOpening(false)
    setStatus('输入要查找的文字。')
    input.current?.focus()
    void api.catalog({ projectId, documentId, workId }).then(data => {
      if (run === epoch.current) setCatalog(data)
    }).catch(e => { if (run === epoch.current) setError(message(e)) })
    return () => { ++epoch.current; drop() }
  }, [projectId, documentId, workId, api, mode])
  useLayoutEffect(() => {
    if (focusResults.current && !opening && !busy) {
      focusResults.current = false
      list.current?.querySelector('button')?.focus()
    }
  }, [page, opening, busy])

  function cancel() {
    ++epoch.current
    drop()
    setBusy(false)
    setOpening(false)
    setPage(null)
    setDetail(null)
    setInvalid(false)
    setError('')
    setStatus('搜索已取消，结果已释放。')
    input.current?.focus()
  }
  async function start(event: FormEvent) {
    event.preventDefault()
    if (!catalog || busy) return
    const normalized = text.replace(/\r\n?/g, '\n')
    if (!normalized.trim() || normalized.length > 256) {
      setInvalid(true)
      setError('请输入 1–256 个 UTF-16 单位的非空文字。')
      input.current?.focus()
      return
    }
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
    setStatus('正在项目中查找…')
    try {
      const data = await api.search({ mode, projectId, documentId, workId, requestId, text: normalized,
        filterWorkId: work || null, worldId: world || null, kinds: kind ? [kind] : [] })
      if (run !== epoch.current) {
        void api.release(projectId, data.snapshotId).catch(() => {})
        return
      }
      snapshot.current = data.snapshotId
      setPage(data)
      setCatalog(data.catalog)
      setStatus(data.hits.length ? '选择结果查看上下文与引用。'
        : data.limited || data.skipped ? '已检查的范围内没有命中，部分内容未能检查。' : '没有找到匹配文字。')
    } catch (e) {
      if (run === epoch.current) { setError(message(e)); setStatus('搜索未完成。') }
    } finally { if (run === epoch.current) setBusy(false) }
  }

  async function act<T>(operation: () => Promise<T>, done: (value: T) => void | Promise<void>) {
    const run = epoch.current
    if (opening || busy) return
    setOpening(true)
    setInvalid(false)
    setError('')
    try {
      const value = await operation()
      if (run === epoch.current) await done(value)
    } catch (e) {
      if (run === epoch.current) setError(message(e))
    } finally { if (run === epoch.current) setOpening(false) }
  }
  function go(load: () => Promise<SearchNavigationTarget>) {
    // Cancellation and a replacement search invalidate even a late second
    // confirmation inside the writer's save boundary.
    const run = epoch.current
    const confirm = async () => {
      if (run !== epoch.current) throw new Error('搜索已取消。')
      const value = await load()
      if (run !== epoch.current) throw new Error('搜索已取消。')
      return value
    }
    void act(confirm, target => onNavigate(target, confirm))
  }
  function move(offset: number) {
    if (!page) return
    void act(() => api.page(projectId, page.snapshotId, offset), data => {
      focusResults.current = true
      setPage(data)
      setDetail(null)
    })
  }
  function resultKey(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    if (event.altKey || event.metaKey || event.ctrlKey || event.shiftKey || event.nativeEvent.isComposing) return
    const buttons = list.current?.querySelectorAll('button')
    if (!buttons?.length) return
    const last = buttons.length - 1
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? last
      : event.key === 'ArrowDown' ? Math.min(last, index + 1)
      : event.key === 'ArrowUp' ? Math.max(0, index - 1) : null
    if (next === null) return
    event.preventDefault()
    buttons[next].focus()
  }
  function close() { ++epoch.current; drop(); onClose() }
  const hasHits = !!page?.hits.length

  return <section className={'project-search' + (hasHits ? ' has-results' : '')} aria-labelledby={heading}>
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
            if (e.key !== 'ArrowDown' || e.altKey || e.ctrlKey || e.shiftKey || e.metaKey ||
                e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229 || !hasHits || opening) return
            e.preventDefault()
            list.current?.querySelector('button')?.focus()
          }}
          aria-describedby={invalid ? alert : undefined} onChange={e => {
            setText(e.target.value)
            if (invalid) { setInvalid(false); setError('') }
          }}/>
      </label>
      <label>作品<select aria-label="作品" value={work} onChange={e => setWork(e.target.value)}>
        <option value="">全部作品</option>
        {catalog?.works.map(w => <option key={w.id} value={w.id}>{w.title}</option>)}
      </select></label>
      <label>类型<select aria-label="类型" value={kind} onChange={e => setKind(e.target.value as SearchKind | '')}>
        <option value="">全部类型</option>
        {catalog?.kinds.map(k => <option key={k} value={k}>{labels[k]}</option>)}
      </select></label>
      <label>关联世界<select aria-label="关联世界" value={world} onChange={e => setWorld(e.target.value)}>
        <option value="">全部世界</option>
        {catalog?.worlds.map(w => <option key={w.id} value={w.id}>{w.title}</option>)}
      </select></label>
      <button className="search-primary" type="submit" disabled={!catalog || busy}>搜索</button>
    </form>
    <div className="search-status">
      <p role="status">{page && <>已捕获 {page.capturedCount} 条结果{page.limited ? '，已达扫描或结果上限' : ''}
        {page.skipped ? '，' + page.skipped + ' 条记录超限或类型暂不支持' : ''}。
        {(page.limited || page.skipped > 0) && '结果不完整，可缩小范围再查找。'}</>}{status}</p>
      {(busy || page) && <button type="button" onClick={cancel}>取消并释放</button>}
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
          go={go} focusAction={focusAction.current}
          back={() => list.current?.querySelector<HTMLButtonElement>('[aria-pressed="true"]')?.focus()}/>}
        {!detail && hasHits && <div className="search-placeholder">
          <Icon name="link" size={24}/><p>命中上下文与引用</p>
          <span>点选结果，或从查找框按 ↓ 进入列表，再按 Enter 查看。</span>
        </div>}
      </div>
      <div className="search-footer">
        <nav aria-label="结果分页">
          <button type="button" disabled={opening || page.offset === 0} onClick={() => move(Math.max(0, page.offset - 50))}>
            <Icon name="chevronLeft" size={14}/>上一页</button>
          <span>第 {Math.floor(page.offset / 50) + 1} 页</span>
          <button type="button" disabled={opening || page.nextOffset === null} onClick={() => page.nextOffset !== null && move(page.nextOffset)}>
            下一页<Icon name="chevronRight" size={14}/></button>
        </nav>
        <button type="button" disabled={opening} onClick={() => go(() => api.origin(projectId, page.snapshotId))}>
          返回搜索前的文档</button>
      </div>
    </>}
  </section>
}
