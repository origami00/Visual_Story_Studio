import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { Icon } from '../Icons'
import { editorText } from '../lineEndings'
import type { Work } from '../native'
import { annotationApi, categories, type Action, type Annotation, type AnnotationSnapshot, type Kind } from './annotationApi'
import { destination, type Destination } from './destinations'
import { captureSelection, paragraphAt, paragraphs, type Span } from './paragraphs'
import { checkedMarks, confirmAnnotation } from './annotationReceipt'
import { afterReview, allMarks, changeFilter, chapterDirectory, orderedMarks, pageSize,
  reviewLimit, reviewMarks, statusLabel, type ReviewFilter } from './review'
import { excerpt, noteKinds, ReviewControls, ReviewList } from './ReviewControls'
import './annotations.css'

interface Props {
  projectId: string
  work: Work
  chapterId: string
  selection: Span | null
  initial?: AnnotationSnapshot
  suggestion?: string
  onLocate: (target: Destination) => void
  onClose: () => void
  onGuard: (pending: boolean) => void
}

const messages: Record<string, string> = {
  REVISION_CONFLICT: '正文已变化。请保留输入，重新打开作品后再定位。',
  COMMAND_PERMISSION_DENIED: '请核对当前项目和作者身份。',
  COMMAND_INVALID: '请检查正文选区和批注内容。',
  MIGRATION_COMMIT_UNKNOWN: '未能确认保存结果。再次提交相同内容将核对原收据。',
  IDEMPOTENCY_KEY_REUSED: '命令与原收据不一致，请刷新核对。',
  PROJECT_BUSY: '项目正在使用中，请稍后重试。',
  MIGRATION_SQL_FAILED: '写入失败。请检查项目目录和剩余空间后重试。',
}
function problem(e: unknown) {
  const value = e instanceof Error ? e.message : String(e)
  return Object.hasOwn(messages, value) ? messages[value]
    : /[\u3400-\u9fff]/u.test(value) ? value : '无法访问书签与批注，请稍后重试。'
}

type Draft =
  | { op: 'create'; kind: Kind; body: string }
  | { op: 'edit' | 'reattach'; row: Annotation; body: string }

function refFor(row: Annotation) { return {id:row.id,version:row.version} }

export function AnnotationPanel(props: Props) {
  const {projectId, work, chapterId} = props
  // Never show or send one project's state against a different project.
  return <Panel key={JSON.stringify([projectId, work.id, work.documentId, chapterId])} {...props}/>
}

function Panel({ projectId, work: currentWork, chapterId, selection, initial, suggestion, onLocate, onClose, onGuard }: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const closeButton = useRef<HTMLButtonElement>(null)
  // Never transplant an existing quote, edit or pending receipt onto a newer revision.
  const [work] = useState(currentWork)
  const stale = currentWork.revision !== work.revision
  const scope = useMemo(() => ({projectId, workId: work.id, documentId: work.documentId,
    expectedRevision: work.revision}), [projectId,work.id,work.documentId,work.revision])
  const chapters = useMemo(() => chapterDirectory(work.chapters), [work.chapters])
  const chapter = chapters.get(chapterId)?.chapter
  const text = useMemo(() => editorText(chapter?.text ?? ''), [chapter?.text])
  const spans = useMemo(() => paragraphs(text), [text])
  const [number, setNumber] = useState(() => selection ? String(paragraphAt(spans, selection.start) || '') : '')
  const paragraph = /^\d+$/.test(number) ? spans[Number(number)-1] : undefined
  const source = useMemo(() => {
    try {
      if (!chapter || chapter.archived) throw new Error('请先切换到可用章节。')
      if (!selection) throw new Error('原文已变化。请先回到正文选择新位置。')
      return { target: { chapterId, ...captureSelection(text,selection.start,selection.end) } }
    } catch (e) { return { error: problem(e) } }
  },[chapter,chapterId,text,selection?.start,selection?.end])

  const [opening] = useState(() => {
    if (!initial) return {}
    try {
      const rows = checkedMarks(initial.rows, chapters)
      if (initial.expectedRevision !== work.revision || !rows.some(r => r.id === initial.selectedId && r.status !== 'dismissed'))
        throw new Error('搜索命中已变化，请重新搜索。')
      return { rows }
    } catch (e) { return { error: problem(e) } }
  })
  const [rows,setRows] = useState<Annotation[] | undefined>(opening.rows)
  const [selected,select] = useState(initial?.selectedId ?? '')
  const [message,say] = useState('')
  const [error,fail] = useState(opening.error ?? '')
  const [refresh,reload] = useState(0)
  const [busy,setBusy] = useState(false)
  const [draft,compose] = useState<Draft | undefined>(() =>
    suggestion ? { op: 'create', kind: 'revision_request', body: suggestion } : undefined)
  const [discard,askDiscard] = useState<'close'|'cancel'>()
  const writingNote = useRef<HTMLTextAreaElement>(null)
  const safeAction = useRef<HTMLButtonElement>(null)
  const composing = useRef(false)
  const dirty = draft?.op==='create' ? !!draft.body : draft?.op==='edit' && draft.body!==draft.row.body
  const [filter,filterBy] = useState(allMarks)
  const [previous,rememberFilter] = useState<ReviewFilter>()
  const [notice,report] = useState('')
  const [unconfirmed,protect] = useState(false)
  const latest = useRef(0)
  const writing = useRef(false)
  const retry = useRef<{ payload: string; key: string; action: Action; feedback: string } | null>(null)
  const guard = useRef(onGuard)
  guard.current = onGuard
  const focusSelection = useRef(false)
  const retryButton = useRef<HTMLButtonElement>(null)
  const ordered = useMemo(() => orderedMarks(rows ?? [], chapters), [rows, chapters])
  const counts = useMemo(() => reviewMarks(ordered, chapters, chapterId, filter), [ordered, chapters, chapterId, filter])
  const { visible } = counts
  const index = Math.max(0, visible.findIndex(r => r.id === selected))
  const row = visible[index]
  const entry = row && chapters.get(row.chapterId)
  const jump = useMemo(() => row && destination(entry?.chapter, row), [entry, row])
  const positions = useMemo(() => entry?.chapter === chapter ? spans : paragraphs(entry?.chapter.text ?? ''),
    [entry, chapter, spans])
  const blocked = busy || !rows || stale
  const full = rows?.length === reviewLimit
  const locked = blocked || !!draft || unconfirmed
  const reviewing = filter.status !== 'all'
  const empty = !rows ? error ? '未能读取标记' : '正在读取标记…' : !rows.length ? '暂无书签或批注' :
    reviewing ? '当前范围没有' + (filter.status === 'open' ? '未处理' : '已解决') + '的批注' : '没有匹配的标记'

  useLayoutEffect(() => {
    const el = dialog.current!
    el.showModal()
    closeButton.current?.focus()
    return () => { latest.current++; guard.current(false); el.close() }
  }, [])
  useLayoutEffect(() => { guard.current(busy || !!draft || unconfirmed) }, [busy,!!draft,unconfirmed])
  useLayoutEffect(() => { if (stale) latest.current++ }, [stale])
  useLayoutEffect(() => {
    if (busy || !error || document.activeElement !== document.body || !dialog.current?.open) return
    // A failed save can leave focus on the page behind the modal after the
    // submit button was disabled. Keep the original, guarded action reachable.
    const next = retryButton.current ?? writingNote.current ?? safeAction.current
    next?.focus()
  }, [busy,error,unconfirmed])
  useLayoutEffect(() => {
    if (!draft) return
    if (discard || draft.op === 'reattach') safeAction.current?.focus()
    else writingNote.current?.focus()
  }, [draft?.op,discard])
  useLayoutEffect(() => {
    const detail = dialog.current?.querySelector('.an-detail')
    if (detail) detail.scrollTop = 0
  }, [row?.id, draft?.op])
  useLayoutEffect(() => {
    const panel = dialog.current
    if (locked || !panel?.open) return
    const active = panel.querySelector<HTMLButtonElement>('.an-list button[aria-pressed=true]')
    // Filter shortcuts can disappear and navigation buttons can become
    // disabled at a boundary. Keep shortcuts inside the modal in both cases,
    // without moving focus out of a live search field or filter.
    const focused = document.activeElement
    if (focusSelection.current || focused === document.body || focused?.matches(':disabled')) {
      focusSelection.current = false
      const target = active ?? panel.querySelector<HTMLElement>('.an-detail')
      target?.focus({ preventScroll: true })
    }
    active?.scrollIntoView({ block: 'nearest' })
  }, [locked, row?.id, filter])
  useEffect(() => {
    // A search hand-off already resolved these rows between two native
    // revision checks. Re-reading here could select an unrelated first row.
    if (stale || (!refresh && initial)) return
    const request = ++latest.current
    setRows(undefined)
    annotationApi.list(scope).then(items => checkedMarks(items, chapters)).then(items => {
      if (latest.current === request) setRows(items)
    }, reason => { if (latest.current === request) fail(problem(reason)) })
    return () => { latest.current++ }
  }, [scope,refresh,initial,chapters,stale])

  function change(patch: Partial<ReviewFilter>) {
    if (locked || writing.current) return
    focusSelection.current = false
    filterBy(changeFilter(filter, patch))
    select('')
    rememberFilter(undefined)
    report('')
    say('')
    fail('')
  }
  function choose(position: number, focus = false) {
    if (locked || writing.current || !visible[position] || position === index) return
    focusSelection.current = focus
    select(visible[position].id)
    report('')
    say('')
    fail('')
  }
  function keys(event: KeyboardEvent<HTMLDialogElement>) {
    event.stopPropagation()
    if (event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229 || composing.current) {
      if (event.key === 'Escape' || event.key === 'Enter') event.preventDefault()
      return
    }
    if (locked || event.shiftKey || event.metaKey) return
    const target = event.target as HTMLElement
    if (event.ctrlKey && event.code === 'KeyF') {
      event.preventDefault()
      const search = dialog.current?.querySelector<HTMLInputElement>('.an-search input')
      search?.focus()
      search?.select()
      return
    }
    if (event.ctrlKey || !row || target.closest('input,textarea,select')) return
    const list = target.closest('.an-list')
    if (!list && !event.altKey) return
    const key = event.key
    const next = key === 'ArrowUp' ? index - 1 : key === 'ArrowDown' ? index + 1 :
      !list ? undefined : key === 'Home' ? 0 : key === 'End' ? visible.length - 1 :
      key === 'PageUp' ? index - pageSize : key === 'PageDown' ? index + pageSize : undefined
    if (next === undefined) return
    event.preventDefault()
    choose(Math.max(0, Math.min(next, visible.length - 1)), true)
  }

  async function save(action: Action, feedback: string) {
    if (writing.current || busy || stale || !rows || composing.current || discard || (action.op === 'create' && full)) return
    if (action.op !== 'create' && (!row || row.readOnly || action.id !== row.id || action.version !== row.version)) {
      fail('标记已变化，请保留输入并重新核对。')
      return
    }
    const payload = JSON.stringify([scope, action])
    if (unconfirmed && retry.current?.payload !== payload) return
    const active = latest.current
    writing.current = true
    guard.current(true)
    setBusy(true)
    fail('')
    say('')
    report('')
    let returned = false
    try {
      if (retry.current?.payload !== payload) retry.current = { payload, key: crypto.randomUUID(), action, feedback }
      const result = await annotationApi.change(scope, action, retry.current.key)
      returned = true
      if (active !== latest.current) return
      const fresh = checkedMarks(await annotationApi.list(scope), chapters)
      if (active !== latest.current) return
      const saved = confirmAnnotation(rows, fresh, action, result)
      const remaining = reviewMarks(orderedMarks(fresh, chapters), chapters, chapterId, filter)
      const next = afterReview(action, saved, filter, index, remaining.visible)
      retry.current = null
      protect(false)
      compose(undefined)
      setRows(fresh)
      focusSelection.current = true
      select(next.selected)
      filterBy(next.filter)
      rememberFilter(next.previous)
      report(next.notice ?? '')
      say(feedback)
    } catch (e) {
      if (active !== latest.current) return
      const code = e instanceof Error ? e.message : String(e)
      // A failed read after a write and an ambiguous transport failure both
      // keep the original key. A refusal on replay cannot undo this guard.
      if (returned || unconfirmed || !Object.hasOwn(messages, code) || code === 'MIGRATION_COMMIT_UNKNOWN') protect(true)
      fail(problem(e))
    } finally { writing.current = false; setBusy(false) }
  }

  function begin(next: Draft) {
    if (locked || writing.current) return
    fail('')
    say('')
    report('')
    compose(next)
  }
  function close(mode:'cancel'|'close') {
    if (writing.current || composing.current) return
    if (discard) { askDiscard(undefined); return }
    if (dirty) { askDiscard(mode); return }
    if (mode==='close' || unconfirmed) onClose()
    else { focusSelection.current = true; compose(undefined); fail('') }
  }
  function status(next: Annotation['status']) {
    if (row && !locked) void save({op:'setStatus', ...refFor(row), status:next},
      next==='open'?'已重新打开':next==='dismissed'?'已收起':'已标为解决')
  }
  function submit() {
    if (!draft || composing.current) return
    if (draft.op==='edit') {
      void save({op:'edit',...refFor(draft.row),body:draft.body},
        draft.row.kind==='bookmark'?'已更新书签':'已更新批注')
    } else if (source.target) {
      if (draft.op==='create') void save({...draft,target:source.target},'已添加批注')
      else void save({op:'reattach',...refFor(draft.row),target:source.target},'已重新定位')
    }
  }
  const editingBookmark = draft?.op==='edit' && draft.row.kind==='bookmark'
  return <dialog ref={dialog} aria-label="书签与批注" className="annotations"
    onCancel={event=>{event.preventDefault();close(draft?'cancel':'close')}}
    onKeyDown={keys} aria-busy={busy}>
    <header className="an-head">
      <Icon name="tag"/><h2>书签与批注</h2>
      <span className="an-clip" title={work.title}>{work.title}</span>
      <button className="tool" ref={closeButton} disabled={busy} aria-label="关闭书签与批注" onClick={()=>close('close')}><Icon name="close"/></button>
    </header>
    <div className="an-target">
      <div className="an-clip"><span>{full ? '标记已达 ' + reviewLimit + ' 条上限' : '新增位置'}　</span><strong>{chapters.get(chapterId)?.label}</strong>
        <p className="an-clip">{source.target ? excerpt(source.target.quote) : source.error}</p></div>
      <button disabled={locked || full || !source.target} onClick={() => source.target &&
        void save({op:'create',kind:'bookmark',body:'',target:source.target},'已添加书签')}>
        <Icon name="tag" size={14}/>添加书签</button>
      <button className="an-primary" disabled={locked || full || !source.target}
        onClick={()=>begin({op:'create',kind:'author_note',body:''})}>
        <Icon name="pencil" size={14}/>添加批注</button>
    </div>
    <ReviewControls filter={filter} change={change} reset={() => change(allMarks)} counts={counts} locked={locked}/>
    <div className="an-main">
      <ReviewList visible={visible} index={index} chapters={chapters} choose={choose} empty={empty} locked={locked}/>
      <div className="an-inspector">
        {!draft && <div className="an-line an-step" role="group" aria-label="按正文顺序校阅">
          <span aria-live="polite">{row ? '第 ' + (index + 1) + ' / ' + visible.length + ' 条' : '按正文顺序'}</span>
          <button disabled={locked || !row || index === 0} title="上一条　Alt+↑" aria-keyshortcuts="Alt+ArrowUp"
            onClick={() => choose(index - 1)}><Icon name="up" size={14}/>上一条</button>
          <button disabled={locked || !row || index + 1 === visible.length} title="下一条　Alt+↓" aria-keyshortcuts="Alt+ArrowDown"
            onClick={() => choose(index + 1)}><Icon name="down" size={14}/>下一条</button>
        </div>}
        <section className="an-detail scroll" aria-label="标记详情" tabIndex={-1}
          data-entity-kind={row && !draft ? 'comment' : undefined} data-entity-id={row?.id}>
        {draft ? <form className="an-compose" onSubmit={e=>{e.preventDefault();submit()}}>
          {draft.op==='reattach' ? <>
            <strong>重新定位</strong>
            <p>原文</p><blockquote>{draft.row.quote}</blockquote>
            <p>新位置 · {chapters.get(chapterId)?.label}</p><blockquote>{source.target?.quote}</blockquote>
            <div className="an-line">
              <button type="submit" className="an-primary" disabled={blocked || !source.target}>确认关联</button>
              <button type="button" ref={safeAction} disabled={busy} onClick={()=>close('cancel')}>取消</button>
            </div>
          </> : <>
            {draft.op==='create' ? <label>批注类别<select aria-label="批注类别" disabled={blocked || unconfirmed || !!discard} value={draft.kind}
              onChange={e=>compose({...draft,kind:e.target.value as Kind})}>
              {noteKinds.map(k=><option key={k} value={k}>{categories[k]}</option>)}
            </select></label> : <strong>{categories[draft.row.kind]} · {chapters.get(draft.row.chapterId)?.label}</strong>}
            <blockquote>{draft.op==='create' ? source.target?.quote : draft.row.quote}</blockquote>
            <label>{editingBookmark?'书签名称':'批注内容'}
              <textarea ref={writingNote} rows={4} value={draft.body} readOnly={stale || busy || unconfirmed || !!discard}
                maxLength={4096} placeholder={editingBookmark?'可留空，默认显示原文':'写下要回头处理的问题…'}
                onChange={e=>compose({...draft,body:e.target.value})}
                onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}/>
            </label>
            {discard ? <div className="an-line" role="alert">
              <span>{unconfirmed ? '上次写入结果尚未确认。放弃本次输入并退出核对？' : '放弃尚未保存的修改？'}</span>
              <button type="button" ref={safeAction} onClick={()=>askDiscard(undefined)}>{stale || unconfirmed ? '返回核对' : '继续编辑'}</button>
              <button type="button" onClick={()=>{
                focusSelection.current = true
                compose(undefined); fail(''); askDiscard(undefined)
                if (discard==='close' || unconfirmed) onClose()
              }}>放弃修改</button>
            </div> : <div className="an-line">
              <button type="submit" className="an-primary"
                disabled={blocked || !dirty || (draft.op === 'create' && (full || !source.target)) ||
                  (!editingBookmark && !draft.body.trim())}>
                {editingBookmark?'保存书签':'保存批注'}</button>
              <button type="button" disabled={busy} onClick={()=>close('cancel')}>取消</button>
              <small>{draft.body.length} / 4096</small>
            </div>}
          </>}
        </form> : row ? <>
          <div className="an-line an-context">
            <b>{categories[row.kind]}</b>
            {!(row.kind === 'bookmark' && row.status === 'open') &&
              <span className="an-state" data-tone={row.status}>{statusLabel[row.status]}</span>}
            {row.readOnly && <small>只读</small>}
          </div>
          <p className="an-location">{entry?.label}{jump && ' · 第 ' + paragraphAt(positions, jump.start) + ' 段'}</p>
          <blockquote key={'quote-' + row.id} data-search-field="quote">{row.quote}</blockquote>
          {row.body && <p key={'body-' + row.id} className="an-body" data-search-field="body">{row.body}</p>}
          {!jump && <p className="an-warning">{row.archived?'章节已归档，请先恢复章节。':'原文已变化，请重新定位。'}</p>}
          <div className="an-line an-actions">
            <button className="an-primary" disabled={!jump || locked} onClick={()=>jump && onLocate(jump)}>定位原文</button>
            {!row.readOnly && (row.status==='open' ? <>
              {row.kind!=='bookmark' && <button disabled={locked} onClick={()=>status('resolved')}><Icon name="check" size={14}/>标为解决</button>}
              <button disabled={locked} onClick={()=>begin({op:'edit',row,body:row.body})}>编辑</button>
              <button disabled={locked || !source.target} onClick={()=>begin({op:'reattach',row,body:''})}>重新定位</button>
            </> : <button disabled={locked} onClick={()=>status('open')}>重新打开</button>)}
            {!row.readOnly && row.status!=='dismissed' && <button disabled={locked} onClick={()=>status('dismissed')}>收起</button>}
          </div>
        </> : <div className="an-finished">
          {filter.status === 'open' && counts.resolved > 0 ? <>
            <Icon name="checkCircle" size={28}/>
            <h3>当前筛选下的批注已全部解决</h3>
            <button onClick={() => change({ status: 'resolved' })}>查看已解决批注</button>
          </> : rows?.length ? <>
            <span>可以更改筛选范围，或重新搜索。</span>
            <button onClick={() => change(allMarks)}>查看全部标记</button>
          </> : <span>{rows ? '选中一句正文，或把光标放到想标记的段落。' : empty}</span>}
        </div>}
        </section>
      </div>
    </div>
    <div className="an-foot" role="group" aria-label="段落跳转与操作结果">
      <div className="an-result">
        {stale ? <span role="alert">正文版本已变化。请复制尚未保存的内容，关闭后重新核对。</span> : error ? <>
          <span role="alert">{error}</span>
          {unconfirmed ? <>
            <span>结果未确认，请重试原操作，或关闭后重开核对。</span>
            <button ref={retryButton} disabled={busy} onClick={() => {
              const attempt = retry.current
              if (attempt) void save(attempt.action, attempt.feedback)
            }}>重试原操作</button>
          </> : (!draft || !rows) && <button ref={retryButton} disabled={busy} onClick={()=>{fail('');reload(n=>n+1)}}>刷新</button>}
        </> : <>
          <span role="status">{busy?'保存中…':message || (rows ? visible.length+' 条标记' : '')}</span>
          {notice && <span>{notice}</span>}
          {previous && !busy && !draft && <button onClick={() => change(previous)}>恢复原筛选</button>}
        </>}
      </div>
      <form onSubmit={e=>{
        e.preventDefault()
        if (paragraph && !locked && !chapter?.archived) onLocate({chapterId,start:paragraph.start,quote:text.slice(paragraph.start,paragraph.end),editorText:text})
      }}>
        <label>本章第 <input disabled={locked} aria-label="段落编号" inputMode="numeric" value={number}
          onChange={e=>setNumber(e.target.value)}/> / {spans.length} 段</label>
        <button disabled={locked || !paragraph || chapter?.archived}>跳转</button>
      </form>
    </div>
  </dialog>
}
