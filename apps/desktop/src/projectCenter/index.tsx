import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { explain, type ProjectSummary } from '../native'
import { diagnoseProject, listRegisteredProjects, type Registry } from './api'
import { filterProjects, ProjectPreferences, type ProjectAction, type Shelf } from './catalog'
import { Diagnostic, type Result } from './Diagnostic'
import './center.css'
export { recordProjectOpened } from './catalog'

type Props = {
  onInspect?: (id: string) => void
  onOpen: (item: ProjectSummary) => void
  onClose: () => void
  opening?: boolean
  failedUpgradeId?: string
  openError?: string
}
const shelves = { all: '全部项目', recent: '最近打开', pinned: '已固定', hidden: '已隐藏' }
const empty = { all: '没有可显示的本机项目。', recent: '成功打开过的项目会出现在这里。',
  pinned: '固定项目后，可以从这里快速打开。', hidden: '隐藏的项目可以在这里恢复显示。' }
const pageSize = 50

export function ProjectCenter({ onOpen, onInspect, onClose, opening = false, failedUpgradeId, openError = '' }: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const search = useRef<HTMLInputElement>(null)
  const list = useRef<HTMLDivElement>(null)
  const openButton = useRef<HTMLButtonElement>(null)
  const failureNotice = useRef<HTMLParagraphElement>(null)
  const wasOpening = useRef(false)
  const [refresh, reload] = useState(0)
  const [data, setData] = useState<Registry>()
  const [failure, fail] = useState('')
  const [preferences, reset] = useState(() => new ProjectPreferences())
  const [prefs, apply] = useState(preferences.initial)
  const [shelf, show] = useState<Shelf>('all')
  const [query, find] = useState('')
  const [selected, select] = useState('')
  const [page, turn] = useState(0)
  const [reports, record] = useState<Record<string, Result>>({})
  const [requested, request] = useState('')
  const [upgradeErrors, remember] = useState<Record<string, string>>({})
  const [checking, check] = useState('')
  const [saving, save] = useState(false)
  const [confirm, ask] = useState(false)
  const [notice, notify] = useState('')
  const [problem, report] = useState('')

  useLayoutEffect(() => {
    const el = dialog.current!
    el.showModal()
    search.current?.focus()
    return () => el.close()
  }, [])
  useEffect(() => {
    let alive = true
    void listRegisteredProjects().then(
      registry => { if (alive) setData(registry) },
      reason => { if (alive) fail(explain(reason)) },
    )
    return () => { alive = false }
  }, [refresh])
  useLayoutEffect(() => {
    if (confirm) dialog.current?.querySelector<HTMLButtonElement>('.pc-cancel')?.focus()
  }, [confirm])
  useLayoutEffect(() => {
    if (!opening && requested && requested === failedUpgradeId && openError)
      remember(previous => ({ ...previous, [requested]: openError }))
    // Native dialogs can't restore focus to a trigger disabled during preflight.
    if (wasOpening.current && !opening) {
      if (openError) failureNotice.current?.focus({ preventScroll: true })
      else openButton.current?.focus()
    }
    wasOpening.current = opening
  }, [opening, failedUpgradeId, requested, openError])

  const results = useMemo(() => filterProjects(data?.projects ?? [], prefs, shelf, query), [data, prefs, shelf, query])
  const pages = Math.max(1, Math.ceil(results.length / pageSize))
  const current = Math.min(page, pages - 1)
  const visible = results.slice(current * pageSize, (current + 1) * pageSize)
  const project = visible.find(p => p.id === selected) ?? visible[0]
  const id = project?.id
  const pinned = !!id && prefs.pinned.includes(id)
  const hidden = shelf === 'hidden'
  const busy = !!checking || saving || opening
  const loading = !data && !failure
  const currentError = id && !opening && id === requested && openError
  const previousUpgrade = id && !opening && upgradeErrors[id]
  const projectError = currentError || previousUpgrade
  const warning = (projectError && `《${project?.title}》${projectError}`) || problem || preferences.warning

  useLayoutEffect(() => { if (list.current) list.current.scrollTop = 0 }, [shelf, query, current])
  function clear() { notify(''); report(''); ask(false) }
  function access(action: (item: ProjectSummary) => void) {
    if (busy || !project || !id) return
    clear()
    request(id)
    // An interrupted upgrade may have committed one or more steps. The old
    // schema and size must not be presented alongside the new failure report.
    record(current => {
      if (!current[id]) return current
      const next = { ...current }
      delete next[id]
      return next
    })
    action(project)
  }
  function choose(next: Shelf) {
    clear()
    show(next)
    turn(0)
    select('')
    find('')
  }
  function refreshList() {
    const store = new ProjectPreferences()
    reset(store)
    apply(store.initial)
    clear()
    record({})
    fail('')
    setData(undefined)
    reload(n => n + 1)
  }
  async function update(action: ProjectAction, message: string) {
    if (saving || opening) return
    clear()
    save(true)
    try {
      const next = await preferences.update(action)
      apply(next)
      notify(message)
      if (action.type === 'pin' && shelf === 'all') turn(0)
    } catch (error) { report(explain(error)) }
    finally { save(false) }
  }
  async function diagnose() {
    if (busy || !id) return
    clear()
    check(id)
    // Keep a delayed result with its requested project, even if the user has moved on.
    let result: Result
    try { result = { report: await diagnoseProject(id), at: Date.now() } }
    catch (error) { result = { error: explain(error) } }
    record(old => ({ ...old, [id]: result }))
    check('')
  }
  function escape() {
    if (confirm) ask(false)
    else if (!saving && !opening) onClose()
  }
  return <dialog className="pc" ref={dialog} aria-label="本机项目中心" onCancel={e => { e.preventDefault(); escape() }}
    onKeyDown={e => {
      e.stopPropagation()
      if (e.nativeEvent.isComposing || e.keyCode === 229) {
        if (e.key === 'Escape') e.preventDefault()
        return
      }
      if (e.ctrlKey && e.code === 'KeyF' && !confirm) {
        e.preventDefault()
        search.current?.focus()
        search.current?.select()
      }
    }}>
    <div className="pc-title">
      <Icon name="folderOpen"/><h2>本机项目中心</h2>
      <span className="spacer"/>
      <button className="tool" aria-label="关闭项目中心" onClick={escape} disabled={saving || opening}><Icon name="close"/></button>
    </div>
    <div className="pc-tools" inert={confirm || opening}>
      <label className="pc-search">
        <Icon name="search" size={15}/>
        <input ref={search} type="search" placeholder="搜索名称、路径或项目 ID" aria-label="搜索本机项目"
          value={query} onChange={e => { clear(); find(e.target.value); select(''); turn(0) }}/>
        <kbd>Ctrl F</kbd>
      </label>
      <button className="tool" aria-label="刷新登记清单" title="刷新登记清单" disabled={loading || busy}
        onClick={refreshList}><Icon name="refresh" size={15}/></button>
    </div>
    <div className="pc-nav" inert={confirm || opening} role="group" aria-label="项目分组">
      {(Object.keys(shelves) as Shelf[]).map(key => <button key={key} aria-pressed={key === shelf}
        onClick={() => choose(key)}>{shelves[key]}</button>)}
      <span className="spacer"/>
      {shelf === 'recent' && !!prefs.recent.length &&
        <button disabled={saving} onClick={() => { clear(); ask(true) }}>清空最近记录</button>}
    </div>
    <div className="pc-body" inert={confirm || opening}>
      <section className="pc-collection" aria-label="项目清单">
        <div className="pc-strip">
          <span>{loading ? '读取登记中…' : failure ? '清单不可用' : results.length.toLocaleString('zh-CN') + ' 个项目'}</span>
          {pages > 1 && <div>
            <button className="tool" aria-label="上一页" disabled={!current} onClick={() => turn(current - 1)}><Icon name="left"/></button>
            {current + 1} / {pages}
            <button className="tool" aria-label="下一页" disabled={current + 1 === pages} onClick={() => turn(current + 1)}><Icon name="right"/></button>
          </div>}
        </div>
        {failure ? <div className="pc-empty"><p role="alert">{failure}</p><button onClick={refreshList}>重新读取</button></div> :
          !visible.length && !loading ? <div className="pc-empty">
            {query.trim() ? <><p>当前分组没有匹配项目。</p>
              <button onClick={() => { find(''); search.current?.focus() }}>清除搜索</button></> : <p>{empty[shelf]}</p>}
          </div> :
          <div ref={list} className="pc-list scroll" role="listbox" aria-label="已登记项目" aria-busy={loading}
            onKeyDown={e => {
              if (e.nativeEvent.isComposing || !['ArrowUp', 'ArrowDown', 'Home', 'End'].includes(e.key)) return
              e.preventDefault()
              const index = project ? visible.indexOf(project) : -1
              const next = e.key === 'Home' ? 0 : e.key === 'End' ? visible.length - 1 : index + (e.key === 'ArrowDown' ? 1 : -1)
              if (!visible[next]) return
              clear()
              select(visible[next].id)
              list.current?.querySelectorAll<HTMLButtonElement>('button')[next]?.focus()
            }}>
            {visible.map(item => <button key={item.id} role="option" data-project-id={item.id}
              aria-selected={item.id === id} tabIndex={item.id === id ? 0 : -1}
              title={item.title + '\n' + item.path} onClick={() => { clear(); select(item.id) }}>
              <Icon name={prefs.pinned.includes(item.id) ? 'pin' : 'folder'} size={16}/>
              <span><b>{item.title}</b><small dir="ltr">{item.path}</small></span>
            </button>)}
          </div>}
      </section>
      {project ? <section className="pc-detail scroll" aria-label="项目详情" key={id}>
        <div className="pc-heading"><Icon name="book" size={18}/><h3>{project.title}</h3></div>
        <div className="pc-path" dir="ltr">{project.path}</div>
        <div className="pc-id">ID　{id}</div>
        <div className="pc-buttons">
          {hidden ? <button disabled={saving} onClick={() => void update({ type: 'restore', id: project.id }, '已恢复显示。')}>
            <Icon name="view" size={14}/>恢复显示</button> : <>
            <button disabled={saving} onClick={() => void update({ type: pinned ? 'unpin' : 'pin', id: project.id },
              pinned ? '已取消固定。' : '已添加到已固定。')}><Icon name="pin" size={14}/>{pinned ? '取消固定' : '固定项目'}</button>
            <button disabled={saving} onClick={() => void update({ type: 'hide', id: project.id }, '已隐藏，可在“已隐藏”中恢复显示。')}>隐藏项目</button>
            {shelf === 'recent' && <button disabled={saving}
              onClick={() => void update({ type: 'forget', id: project.id }, '已从最近打开移除，登记和项目文件保留。')}>移出最近</button>}
          </>}
        </div>
        <div className="pc-inspect">
          <div className="pc-line">
            <b>状态与存储</b>
            {onInspect && <button disabled={busy || !id} onClick={() => access(item => onInspect(item.id))}>检查保全副本</button>}
            <button disabled={busy} onClick={() => void diagnose()}><Icon name="info" size={14}/>
              {checking === id ? '诊断中…' : reports[id] ? '重新诊断' : '诊断项目'}</button>
          </div>
          <Diagnostic pending={checking === project.id} result={reports[project.id]}/>
        </div>
      </section> : <div className="pc-empty"><Icon name="folder" size={31}/><p>选择项目查看登记信息</p></div>}
    </div>
    <div className="pc-bottom">
      {confirm ? <>
        <p>清空全部最近打开记录，包括已隐藏的项目？项目文件和固定状态会保留。</p>
        <button onClick={() => void update({ type: 'clearRecent' }, '已清空最近打开记录。')}>确认清空</button>
        <button className="pc-cancel" onClick={() => ask(false)}>取消</button>
      </> : <>
        <div key={id} className="pc-status" aria-live="polite">
          {warning && <p ref={failureNotice} tabIndex={-1} className="pc-warning" role="alert">{warning}</p>}
          {currentError && previousUpgrade && failedUpgradeId !== id &&
            <p className="pc-warning" role="alert">《{project?.title}》{previousUpgrade}</p>}
          {!!data?.invalidCount && <p className="pc-warning">{data.invalidCount} 条登记无法读取，已跳过。</p>}
          {!warning && <p>{opening ? '正在打开项目…' : notice || (checking ? '正在诊断项目，切换选择不会中止检查。' :
            hidden ? '恢复显示后即可打开项目。' : '隐藏仅影响列表，项目文件会保留。')}</p>}
        </div>
        <button onClick={escape} disabled={saving || opening}>关闭</button>
        <button ref={openButton} className="primary" disabled={!project || hidden || busy || loading}
          onClick={() => access(onOpen)}><Icon name="folderOpen" size={15}/>打开项目</button>
      </>}
    </div>
  </dialog>
}
