import {
  useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState,
  type KeyboardEvent, type ReactNode,
} from 'react'
import { DeferredComparison } from './DeferredComparison'
import { historyApi, type HistoryEntry } from './historyApi'
import { kindLabels, timelineRows, newestFirst, sourceLabel, starred, versionNameError, type VersionFilter } from './historyList'
import { Icon } from './Icons'
import { explain, type Chapter, type Work } from './native'
import './history-pane.css'

export type HistoryPaneProps = {
  projectId: string
  works: Work[]
  work: Work
  chapter: Chapter
  text: string
  busy: boolean
  refresh: number
  onName: (name: string, note: string) => Promise<void>
  onStar: (entry: HistoryEntry) => Promise<void>
  onRestore: (entry: HistoryEntry, preview: string) => Promise<void>
  onDialog: (open: boolean) => void
  openName: number
}

const dayTime = new Intl.DateTimeFormat('zh-CN', {
  year: 'numeric', month: '2-digit', day: '2-digit',
  hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false,
})
const displayTime = (entry: HistoryEntry) => dayTime.format(entry.createdAt)
const displayName = (entry: HistoryEntry) => entry.name || kindLabels[entry.kind]
const optionTitle = (entry: HistoryEntry) => displayName(entry) + ' · ' + displayTime(entry) + ' · r' + entry.revision
const noEntries: HistoryEntry[] = []

// A newly selected record cannot inherit the previous request's text, even for a single render.
function useRead<T>(load: (() => Promise<T>) | null, refresh = 0) {
  const [attempt, retry] = useState(0)
  const [result, setResult] = useState<{ load: typeof load; data?: T; error?: string }>()
  useEffect(() => {
    if (!load) return
    let live = true
    load().then(
      data => { if (live) setResult({ load, data }) },
      error => { if (live) setResult({ load, error: explain(error) }) },
    )
    return () => { live = false }
  }, [load, refresh, attempt])
  return {
    data: result?.load === load ? result.data : undefined,
    error: result?.load === load ? result.error : undefined,
    retry: () => { setResult(undefined); retry(n => n + 1) },
  }
}

type Scope = { projectId: string; documentId: string; chapterId: string }
function usePreview(scope: Scope, id?: string) {
  const { projectId, documentId, chapterId } = scope
  const load = useMemo(() => id ? () => historyApi.preview(projectId, documentId, chapterId, id) : null,
    [projectId, documentId, chapterId, id])
  return useRead(load)
}

function ReadIssue({ error, retry }: { error: string; retry: () => void }) {
  return <div className="vh-issue" role="alert"><span>{error}</span><button onClick={retry}>重试读取</button></div>
}

type ModalProps = {
  title: string; onDialog: HistoryPaneProps['onDialog']; close: () => void
  children: ReactNode; pending?: boolean; wide?: boolean
}
function HistoryDialog({ title, onDialog, close, children, pending, wide }: ModalProps) {
  const ref = useRef<HTMLDialogElement>(null)
  const report = useRef(onDialog)
  useLayoutEffect(() => { report.current = onDialog }, [onDialog])
  useLayoutEffect(() => {
    const dialog = ref.current!
    const previous = document.activeElement
    dialog.showModal()
    report.current(true)
    dialog.querySelector<HTMLElement>('[data-initial]')?.focus()
    return () => {
      dialog.close()
      report.current(false)
      if (previous instanceof HTMLElement && previous.isConnected) previous.focus({ preventScroll: true })
    }
  }, [])
  return <dialog ref={ref} aria-label={title} data-testid="history-dialog"
    className={'modal vh-dialog' + (wide ? ' vh-wide' : '')}
    onCancel={e => { e.preventDefault(); if (!pending) close() }}
    onKeyDown={e => {
      e.stopPropagation()
      if (e.key==='F5' || ((e.ctrlKey || e.metaKey) && ['KeyS','KeyW','KeyR','KeyP'].includes(e.code))) e.preventDefault()
    }}>
    <div className="modal-title">
      <h2>{title}</h2>
      <button className="tool" aria-label="关闭对话框" disabled={pending} onClick={close}
        data-testid={wide ? 'history-cancel' : undefined}><Icon name="close"/></button>
    </div>
    {children}
  </dialog>
}

type Change = { kind: 'name' } | { kind: 'restore'; entry: HistoryEntry; preview: string }
type ActionProps = Pick<HistoryPaneProps, 'busy' | 'onName' | 'onRestore' | 'onDialog'> & {
  change: Change; sourceTitle: string; enabled: boolean; close: () => void
}
function ChangeDialog({ change, sourceTitle, enabled, busy, close, onName, onRestore, onDialog }: ActionProps) {
  const [name, setName] = useState('')
  const [note, setNote] = useState('')
  const [error, setError] = useState('')
  const [pending, setPending] = useState(false)
  const submitting = useRef(false)
  const naming = change.kind === 'name'
  const invalid = naming ? versionNameError(name, note) : ''
  async function submit() {
    if (submitting.current || busy || !enabled || invalid) return
    submitting.current = true
    setPending(true)
    setError('')
    try {
      if (change.kind === 'name') await onName(name.trim(), note)
      else await onRestore(change.entry, change.preview)
      close()
    } catch (err) {
      setError(explain(err))
    } finally {
      submitting.current = false
      setPending(false)
    }
  }
  return <HistoryDialog title={naming ? '创建命名版本' : '恢复历史版本'} onDialog={onDialog} close={close} pending={pending}>
    <form className="vh-form" onSubmit={e => { e.preventDefault(); void submit() }}>
      <p className="vh-path">{sourceTitle}</p>
      {change.kind === 'name' ? <>
        <label>版本名称<input data-testid="name-input" data-initial value={name} disabled={pending}
          placeholder="例如：交编辑初稿" onChange={e => setName(e.target.value)}/></label>
        <label>备注 <small>选填</small><textarea data-testid="note-input" rows={4}
          value={note} disabled={pending} onChange={e => setNote(e.target.value)}/></label>
        {invalid && (name || note) && <p className="form-error">{invalid}</p>}
      </> : <>
        <p>将当前章的正文替换为「{displayName(change.entry)}」的内容。恢复前的正文会保留在版本历史中。</p>
        <p className="vh-meta">{displayTime(change.entry)} · {change.entry.chars} 字符</p>
      </>}
      {!enabled && <p role="alert">当前编辑的章节已变更，请关闭后重新选择。</p>}
      {error && <p role="alert" className="form-error">{error}</p>}
      <div className="actions">
        <button type="button" disabled={pending} data-initial={naming ? undefined : true}
          data-testid="history-cancel" onClick={close}>取消</button>
        <button className="primary" type="submit" data-testid="history-confirm"
          disabled={pending || busy || !enabled || !!invalid}>{pending ? '写入中…' : naming ? '创建版本' : '确认恢复'}</button>
      </div>
    </form>
  </HistoryDialog>
}

type Comparison = { left: string; leftLabel: string; target?: HistoryEntry; current: string }
function CompareDialog({ comparison, scope, onDialog, close }: {
  comparison: Comparison; scope: Scope; onDialog: ModalProps['onDialog']; close: () => void
}) {
  const other = usePreview(scope, comparison.target?.id)
  const right = comparison.target ? other.data : comparison.current
  return <HistoryDialog title="版本对比" wide onDialog={onDialog} close={close}>
    {other.error ? <ReadIssue error={other.error} retry={other.retry}/> : right === undefined ?
      <p className="vh-message" role="status">正在读取对比正文…</p> :
      <DeferredComparison left={comparison.left} right={right} leftLabel={comparison.leftLabel}
        rightLabel={comparison.target ? optionTitle(comparison.target) : '当前正文'}/>}
  </HistoryDialog>
}

type BrowserProps = Pick<HistoryPaneProps, 'busy' | 'refresh' | 'onDialog' | 'onName' | 'onRestore' | 'onStar'> & {
  scope: Scope; current: string; currentRevision:number; editable: boolean; title: string
}
function HistoryBrowser({ scope, current, currentRevision, editable, title, refresh, busy, onDialog, onName, onStar, onRestore }: BrowserProps) {
  const { projectId, documentId, chapterId } = scope
  const load = useCallback(async () => newestFirst(await historyApi.list(projectId, documentId, chapterId)),
    [projectId, documentId, chapterId])
  const list = useRead(load, refresh)
  const entries = list.data ?? noEntries
  const [query, search] = useState('')
  const [filter, setFilter] = useState<VersionFilter>('all')
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(() => new Set())
  const visible = useMemo(() => timelineRows(entries, filter, query, expanded), [entries, filter, query, expanded])
  const allEntries = useMemo(() => entries.flatMap(item => [item, ...(item.edits ?? [])]), [entries])
  const [chosen, select] = useState('')
  const activeRow = visible.find(row => row.entry.id === chosen) ?? visible[0]
  const entry = activeRow?.entry
  function toggleGroup(id: string) {
    setExpanded(old => {
      const next = new Set(old)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  }
  const preview = usePreview(scope, entry?.id)
  const [targetId, setTarget] = useState('')
  const target = targetId !== entry?.id ? allEntries.find(item => item.id === targetId) : undefined
  const entryId = entry?.id
  const comparisonOptions = useMemo(() => allEntries.filter(item => item.id !== entryId).map(item =>
    <option key={item.id} value={item.id}>{optionTitle(item)}</option>), [allEntries, entryId])
  const [comparison, compare] = useState<Comparison>()
  const [restore, askRestore] = useState<Extract<Change, { kind: 'restore' }>>()
  const same = preview.data !== undefined && preview.data === current
  const [starError, setStarError] = useState('')
  const starLock=useRef(false)
  async function mark(item:HistoryEntry) {
    if (!editable || busy || starLock.current || item.kind!=='manual') return
    starLock.current=true
    setStarError('')
    try { await onStar(item) }
    catch (err) { setStarError(explain(err)) }
    finally { starLock.current=false }
  }
  function navigate(e: KeyboardEvent<HTMLDivElement>) {
    if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || !entry) return
    if (!(e.target instanceof HTMLElement) || e.target.closest('[data-testid=history-expand]')) return
    const index = visible.indexOf(activeRow)
    const position: Record<string, number> = {
      ArrowDown: Math.min(index + 1, visible.length - 1), ArrowUp: Math.max(index - 1, 0),
      Home: 0, End: visible.length - 1,
    }
    if (!Object.hasOwn(position, e.key)) return
    e.preventDefault()
    e.stopPropagation()
    const next = position[e.key]
    select(visible[next].entry.id)
    e.currentTarget.querySelectorAll<HTMLButtonElement>('[data-testid=history-row]')[next]?.focus()
  }
  return <>
    <div className="vh-search">
      <label><Icon name="search" size={14}/><input type="search" aria-label="搜索历史版本" data-testid="history-search"
        placeholder="搜索名称、备注或章名" value={query} onChange={e => search(e.target.value)}/></label>
      <select aria-label="版本类型" data-testid="history-filter" value={filter}
        onChange={e => setFilter(e.target.value as VersionFilter)}>
        <option value="all">全部类型</option><option value="manual">命名版本</option>
        <option value="starred">已标星</option>
        <option value="automatic">自动保存</option><option value="structure">章节变更</option><option value="restore">恢复记录</option>
      </select>
    </div>
    <div className="vh-columns">
      <section className="vh-timeline" aria-label="版本时间线">
        <h3>时间线 <small>{list.data && visible.length + ' 条'}　当前修订 r{currentRevision}</small></h3>
        {list.error ? <ReadIssue error={list.error} retry={list.retry}/> : list.data === undefined ?
          <p className="vh-message" role="status">正在读取版本…</p> : !visible.length ?
          <p className="vh-message" role="status">{entries.length ? '没有匹配的版本。' : '本章还没有历史版本。'}</p> :
          <div className="vh-rows" role="group" aria-label="历史版本" onKeyDown={navigate}>
            {visible.map(({ entry: item, nested, count, expanded: open }) => <div key={item.id} className="vh-row" data-nested={nested}>
              <button type="button" aria-pressed={entry?.id === item.id} tabIndex={entry?.id === item.id ? 0 : -1}
                className="vh-entry" data-testid="history-row" data-kind={item.kind} data-id={item.id} onClick={() => select(item.id)}>
                <Icon name={item.kind === 'manual' ? 'tag' : item.kind === 'structure' ? 'outline' : item.kind === 'automatic' ? 'clock' : 'history'} size={15}/>
                <span><strong>{starred(item) && <span className="vh-star" aria-label="已标星">★ </span>}{displayName(item)}</strong><small>{kindLabels[item.kind]} · {displayTime(item)}</small></span>
              </button>
              {count > 0 && <button type="button" className="vh-expand" data-testid="history-expand" data-id={item.id}
                aria-expanded={open} aria-label={(open ? '收起' : '展开') + count + ' 条较早保存明细'}
                onClick={() => toggleGroup(item.id)}><Icon name={open ? 'up' : 'down'} size={12}/>{count + 1} 次</button>}
            </div>)}
          </div>}
      </section>
      {entry && <section className="vh-detail" aria-label="版本详情">
        <header><h3>版本预览</h3>{same && <small className="vh-match">{entry.revision===currentRevision ? '当前版本' : '与当前正文相同'}</small>}</header>
        <div className="vh-summary"><div className="vh-summary-title"><strong>{displayName(entry)}</strong>
          {entry.kind==='manual' && <button data-testid="history-star" type="button" aria-pressed={starred(entry)}
            disabled={!editable || busy || preview.data===undefined} onClick={()=>void mark(entry)}>
            {starred(entry)?'★ 已标星':'☆ 标星'}</button>}</div>
          <p title={'记录标识 ' + entry.id}>{entry.chapterTitle} · {kindLabels[entry.kind]} · {sourceLabel(entry.source)} · r{entry.revision} · {entry.chars} 字符（含空白）</p>
          {starError && <p role="alert" className="form-error">{starError}</p>}
          {entry.note && <p className="vh-note">{entry.note}</p>}</div>
        {preview.error ? <ReadIssue error={preview.error} retry={preview.retry}/> : preview.data === undefined ?
          <p className="vh-message" role="status">正在读取正文…</p> :
          <article tabIndex={0} aria-label="只读版本正文" data-testid="history-preview" className="vh-text">{preview.data}</article>}
        <div className="vh-controls">
          <label>对比目标<select aria-label="对比目标" data-testid="history-target"
            value={target?.id ?? ''} onChange={e => setTarget(e.target.value)}>
            <option value="">当前正文</option>
            {comparisonOptions}
          </select></label>
          <div><button data-testid="history-compare-open" disabled={preview.data === undefined}
            onClick={() => { if (preview.data !== undefined) compare({ left: preview.data, leftLabel: optionTitle(entry), target, current }) }}>
            <Icon name="splitX" size={14}/>对比</button>
            <button data-testid="history-restore" disabled={!editable || busy || preview.data === undefined}
              title={editable ? '恢复到当前编辑的章节' : '仅可恢复当前正在编辑的章节'}
              onClick={() => { if (editable && preview.data !== undefined) askRestore({ kind: 'restore', entry, preview: preview.data }) }}>
              <Icon name="history" size={14}/>恢复此版</button></div>
        </div>
      </section>}
    </div>
    {comparison && <CompareDialog comparison={comparison} scope={scope} onDialog={onDialog} close={() => compare(undefined)}/>}
    {restore && <ChangeDialog change={restore} enabled={editable} sourceTitle={title} busy={busy} onName={onName}
      onRestore={onRestore} onDialog={onDialog} close={() => askRestore(undefined)}/>}
  </>
}

export function HistoryPane(props: HistoryPaneProps) {
  const { projectId, works, work, chapter, text, busy, openName } = props
  const [pin, setPin] = useState<{ work: string; chapter: string }>()
  const pinnedWork = pin && works.find(item => item.id === pin.work)
  const pinnedChapter = pinnedWork?.chapters.find(item => item.id === pin?.chapter)
  const viewedWork = pinnedWork && pinnedChapter ? pinnedWork : work
  const viewedChapter = pinnedChapter ?? chapter
  const editing = viewedWork.documentId === work.documentId && viewedChapter.id === chapter.id
  const editable = editing && !viewedChapter.archived
  const title = viewedWork.title + ' / ' + viewedChapter.title
  const scope = { projectId, documentId: viewedWork.documentId, chapterId: viewedChapter.id }
  const scopeKey = JSON.stringify([projectId, scope.documentId, scope.chapterId])
  const activeKey = JSON.stringify([projectId, work.documentId, chapter.id])
  const [nameFor, nameChapter] = useState('')
  const seenCommand = useRef(0)
  useLayoutEffect(() => {
    if (openName > 0 && openName !== seenCommand.current && !chapter.archived) {
      setPin(undefined)
      nameChapter(activeKey)
    }
    seenCommand.current = openName
  }, [openName, activeKey, chapter.archived])

  return <div data-testid="history-pane" className="vh-pane">
    <div className="vh-scope">
      <label>作品<select aria-label="历史作品" data-testid="history-work" value={viewedWork.id} onChange={e => {
        const next = works.find(item => item.id === e.target.value)
        const first = next?.id === work.id ? chapter : next?.chapters.find(item => !item.archived) ?? next?.chapters[0]
        if (next && first) setPin({ work: next.id, chapter: first.id })
      }}>{works.map(item => <option key={item.id} value={item.id}>{item.title}</option>)}</select></label>
      <label>章节<select aria-label="历史章节" data-testid="history-chapter" value={viewedChapter.id}
        onChange={e => setPin({ work: viewedWork.id, chapter: e.target.value })}>
        {viewedWork.chapters.map(item => <option key={item.id} value={item.id}>{item.title}{item.archived && '（已归档）'}</option>)}
      </select></label>
    </div>
    <div className="vh-toolbar">
      <label><input type="checkbox" data-testid="history-follow" checked={!pinnedChapter} onChange={e =>
        setPin(e.target.checked ? undefined : { work: viewedWork.id, chapter: viewedChapter.id })}/>跟随当前章</label>
      <button data-testid="history-name" disabled={busy || !editable} onClick={() => nameChapter(activeKey)}>
        <Icon name="tag" size={14}/>创建命名版本</button>
    </div>
    {!editable && <p className="vh-readonly">{viewedChapter.archived ? '已归档 · 只读' : '浏览其他章节 · 只读'}</p>}
    <HistoryBrowser key={scopeKey} scope={scope} current={editing ? text : viewedChapter.text}
      editable={editable} title={title} refresh={props.refresh} busy={busy} currentRevision={viewedWork.revision} onStar={props.onStar}
      onDialog={props.onDialog} onName={props.onName} onRestore={props.onRestore}/>
    {nameFor && <ChangeDialog change={{ kind: 'name' }} enabled={editable && activeKey === nameFor} sourceTitle={title}
      busy={busy} onName={props.onName} onRestore={props.onRestore} onDialog={props.onDialog} close={() => nameChapter('')}/>}
  </div>
}
