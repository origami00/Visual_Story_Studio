import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { editorText } from '../lineEndings'
import type { Work } from '../native'
import { annotationApi, categories, type Action, type Annotation, type AnnotationSnapshot, type Kind } from './annotationApi'
import { destination, type Destination } from './destinations'
import { captureSelection, paragraphAt, paragraphs, type Span } from './paragraphs'
import './annotations.css'

interface Props {
  projectId: string
  work: Work
  chapterId: string
  selection: Span | null
  initial?: AnnotationSnapshot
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
}
function problem(e: unknown) {
  const value = e instanceof Error ? e.message : String(e)
  return Object.hasOwn(messages, value) ? messages[value]
    : /[\u3400-\u9fff]/u.test(value) ? value : '无法访问书签与批注，请稍后重试。'
}

function excerpt(value: string) {
  const first = value.slice(0, 120).replace(/\s+/gu, ' ').trim()
  return value.length > 120 ? first.replace(/[\uD800-\uDBFF]$/u, '') + '…' : first
}

type Draft =
  | { op: 'create'; kind: Kind; body: string }
  | { op: 'edit' | 'reattach'; row: Annotation; body: string }

const statusLabel = {open:'进行中',resolved:'已解决',dismissed:'已收起'}
const noteKinds = (Object.keys(categories) as Kind[]).filter(k=>k !== 'bookmark')
function refFor(row: Annotation) { return {id:row.id,version:row.version} }

export function AnnotationPanel(props: Props) {
  const {projectId, work, chapterId} = props
  // Never show or send one project's state against a different project.
  return <Panel key={JSON.stringify([projectId, work.id, work.documentId, chapterId])} {...props}/>
}

function Panel({ projectId, work, chapterId, selection, initial, onLocate, onClose, onGuard }: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const closeButton = useRef<HTMLButtonElement>(null)
  const scope = useMemo(() => ({projectId, workId: work.id, documentId: work.documentId,
    expectedRevision: work.revision}), [projectId,work.id,work.documentId,work.revision])
  const chapters = useMemo(() => {
    let n = 0
    return new Map(work.chapters.map(ch => [ch.id, {
      chapter: ch, label: (ch.archived ? '已归档' : String(++n)) + ' · ' + ch.title,
    }]))
  }, [work.chapters])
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

  const [rows,setRows] = useState<Annotation[] | undefined>(initial?.rows)
  const [selected,select] = useState(initial?.selectedId ?? '')
  const [message,say] = useState('')
  const [error,fail] = useState('')
  const [refresh,reload] = useState(0)
  const [busy,setBusy] = useState(false)
  const [draft,compose] = useState<Draft>()
  const [discard,askDiscard] = useState<'close'|'cancel'>()
  const writingNote = useRef<HTMLTextAreaElement>(null)
  const composing = useRef(false)
  const dirty = draft?.op==='create' ? !!draft.body : draft?.op==='edit' && draft.body!==draft.row.body
  const [filter,filterBy] = useState('active')
  const [query,search] = useState('')
  const [limit,setLimit] = useState(60)
  const latest = useRef(0)
  const writing = useRef(false)
  const retry = useRef<{ payload: string; key: string } | null>(null)
  const guard = useRef(onGuard)
  guard.current = onGuard
  const current = rows?.find(r => r.id === selected)
  const visible = useMemo(() => {
    const q = query.trim().toLowerCase()
    return (rows ?? []).filter(row => {
      if (filter === 'dismissed' ? row.status !== 'dismissed' : row.status === 'dismissed') return false
      if (filter === 'bookmark' && row.kind !== 'bookmark') return false
      if (filter === 'note' && row.kind === 'bookmark') return false
      if (filter === 'lost' && (row.start !== null || row.archived)) return false
      return !q || [row.body,row.quote,chapters.get(row.chapterId)?.label ?? '',categories[row.kind]]
        .some(s => s.toLowerCase().includes(q))
    })
  }, [rows,query,filter,chapters])
  const row = (current && visible.includes(current)) ? current : visible[0]
  const shown = visible.slice(0,limit)
  if (row && !shown.includes(row)) shown.unshift(row)
  const jump = row && destination(chapters.get(row.chapterId)?.chapter,row)
  const blocked = busy || !rows
  const locked = blocked || !!draft

  useLayoutEffect(() => {
    const el = dialog.current!
    el.showModal()
    closeButton.current?.focus()
    return () => { latest.current++; guard.current(false); el.close() }
  }, [])
  useLayoutEffect(() => { guard.current(busy || !!draft) }, [busy,!!draft])
  useLayoutEffect(() => {
    if (draft && !discard) writingNote.current?.focus()
  }, [draft?.op,discard])
  useEffect(() => {
    // A search hand-off already resolved these rows between two native
    // revision checks. Re-reading here could select an unrelated first row.
    if (!refresh && initial?.expectedRevision === scope.expectedRevision) return
    const request = ++latest.current
    setRows(undefined)
    annotationApi.list(scope).then(items => {
      if (latest.current === request) setRows(items)
    }, reason => { if (latest.current === request) fail(problem(reason)) })
    return () => { latest.current++ }
  }, [scope,refresh,initial])

  async function save(action: Action, feedback: string) {
    if (writing.current || blocked || composing.current || discard) return
    const active = latest.current
    writing.current = true
    setBusy(true)
    fail('')
    say('')
    try {
      const payload = JSON.stringify([scope, action])
      if (retry.current?.payload !== payload) retry.current = { payload, key: crypto.randomUUID() }
      const result = await annotationApi.change(scope, action, retry.current.key)
      if (active !== latest.current) return
      retry.current = null
      compose(undefined)
      select(result.id)
      search('')
      filterBy(action.op === 'setStatus' && action.status === 'dismissed' ? 'dismissed' : 'active')
      setLimit(60)
      say(feedback)
      setRows(undefined)
      reload(n => n + 1)
    } catch (e) {
      if (active === latest.current) fail(problem(e))
    } finally { writing.current = false; setBusy(false) }
  }

  function begin(next: Draft) {
    fail('')
    say('')
    compose(next)
  }
  function close(mode:'cancel'|'close') {
    if (writing.current || composing.current) return
    if (discard) { askDiscard(undefined); return }
    if (dirty) { askDiscard(mode); return }
    if (mode==='close') onClose()
    else { compose(undefined); fail('') }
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
    onKeyDown={event=>{
      event.stopPropagation()
      if (event.key==='Escape' && (event.nativeEvent.isComposing || event.nativeEvent.keyCode===229))
        event.preventDefault()
    }}>
    <header className="an-head">
      <Icon name="tag"/><h2>书签与批注</h2>
      <span className="an-clip" title={work.title}>{work.title}</span>
      <button className="tool" ref={closeButton} disabled={busy} aria-label="关闭书签与批注" onClick={()=>close('close')}><Icon name="close"/></button>
    </header>
    <div className="an-target">
      <div className="an-clip"><strong>{chapters.get(chapterId)?.label}</strong>
        <p className="an-clip">{source.target ? excerpt(source.target.quote) : source.error}</p></div>
      <button disabled={locked || !source.target} onClick={() => source.target &&
        void save({op:'create',kind:'bookmark',body:'',target:source.target},'已添加书签')}>
        <Icon name="tag" size={14}/>添加书签</button>
      <button className="an-primary" disabled={locked || !source.target}
        onClick={()=>begin({op:'create',kind:'author_note',body:''})}>
        <Icon name="pencil" size={14}/>添加批注</button>
    </div>
    <div className="an-main">
      <div className="an-nav" inert={!!draft || busy}>
        <div className="an-find">
          <input type="search" placeholder="搜索章名或内容" aria-label="搜索标记"
            value={query} onChange={e=>{search(e.target.value);setLimit(60)}}/>
          <select aria-label="筛选标记" value={filter} onChange={e=>{filterBy(e.target.value);setLimit(60)}}>
            <option value="active">全部</option><option value="bookmark">书签</option>
            <option value="note">批注</option><option value="lost">待定位</option>
            <option value="dismissed">已收起</option>
          </select>
        </div>
        <div className="an-list scroll" role="group" aria-label="标记列表">
          {shown.map(r=><button key={r.id}
            aria-pressed={row?.id===r.id} disabled={busy} onClick={()=>select(r.id)}>
            <span className="an-clip"><b>{categories[r.kind]}</b>　{chapters.get(r.chapterId)?.label}</span>
            <span className="an-clip">{excerpt(r.body || r.quote)}</span>
            {r.archived ? <small>章节已归档</small> : r.start===null ? <small>待重新定位</small> :
              r.status==='resolved' && <small>已解决</small>}
          </button>)}
          {visible.length>limit && <button onClick={()=>setLimit(n=>n+60)}>显示更多</button>}
          {rows && !visible.length && <p className="an-empty">{rows.length?'没有匹配的标记':'暂无书签或批注'}</p>}
        </div>
      </div>
      <section className="an-detail scroll" aria-label="标记详情"
        data-entity-kind={row && !draft ? 'comment' : undefined} data-entity-id={row?.id}>
        {draft ? <form className="an-compose" onSubmit={e=>{e.preventDefault();submit()}}>
          {draft.op==='reattach' ? <>
            <strong>重新定位</strong>
            <p>原文</p><blockquote>{draft.row.quote}</blockquote>
            <p>新位置 · {chapters.get(chapterId)?.label}</p><blockquote>{source.target?.quote}</blockquote>
            <div className="an-line">
              <button type="submit" className="an-primary" disabled={blocked || !source.target}>确认关联</button>
              <button type="button" disabled={busy} onClick={()=>close('cancel')}>取消</button>
            </div>
          </> : <>
            {draft.op==='create' ? <label>批注类别<select disabled={busy} value={draft.kind}
              onChange={e=>compose({...draft,kind:e.target.value as Kind})}>
              {noteKinds.map(k=><option key={k} value={k}>{categories[k]}</option>)}
            </select></label> : <strong>{categories[draft.row.kind]} · {chapters.get(draft.row.chapterId)?.label}</strong>}
            <blockquote>{draft.op==='create' ? source.target?.quote : draft.row.quote}</blockquote>
            <label>{editingBookmark?'书签名称':'批注内容'}
              <textarea ref={writingNote} rows={4} value={draft.body} readOnly={busy || !!discard}
                maxLength={4096} placeholder={editingBookmark?'可留空，默认显示原文':'写下要回头处理的问题…'}
                onChange={e=>compose({...draft,body:e.target.value})}
                onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}/>
            </label>
            {discard ? <div className="an-line" role="alert">
              <span>放弃尚未保存的修改？</span>
              <button type="button" onClick={()=>askDiscard(undefined)}>继续编辑</button>
              <button type="button" onClick={()=>{
                compose(undefined); fail(''); askDiscard(undefined)
                if (discard==='close') onClose()
              }}>放弃修改</button>
            </div> : <div className="an-line">
              <button type="submit" className="an-primary"
                disabled={blocked || !dirty || (!editingBookmark && !draft.body.trim())}>
                {editingBookmark?'保存书签':'保存批注'}</button>
              <button type="button" disabled={busy} onClick={()=>close('cancel')}>取消</button>
              <small>{draft.body.length} / 4096</small>
            </div>}
          </>}
        </form> : row ? <>
          <div className="an-line"><b>{categories[row.kind]}</b>
            <span className="an-clip">{chapters.get(row.chapterId)?.label}</span></div>
          <small>{statusLabel[row.status]}{row.readOnly?' · 只读':''}</small>
          <blockquote key={'quote-' + row.id} data-search-field="quote">{row.quote}</blockquote>
          {row.body && <p key={'body-' + row.id} className="an-body" data-search-field="body">{row.body}</p>}
          {!jump && <p className="an-warning">{row.archived?'章节已归档，请先恢复章节。':'原文已变化，请重新定位。'}</p>}
          <div className="an-line">
            <button className="an-primary" disabled={!jump || busy} onClick={()=>jump && onLocate(jump)}>定位原文</button>
            {!row.readOnly && (row.status==='open' ? <>
              <button disabled={busy} onClick={()=>begin({op:'edit',row,body:row.body})}>编辑</button>
              <button disabled={busy || !source.target} onClick={()=>begin({op:'reattach',row,body:''})}>重新定位</button>
              {row.kind!=='bookmark' && <button disabled={busy} onClick={()=>status('resolved')}>标为解决</button>}
            </> : <button disabled={busy} onClick={()=>status('open')}>重新打开</button>)}
            {!row.readOnly && row.status!=='dismissed' && <button disabled={busy} onClick={()=>status('dismissed')}>收起</button>}
          </div>
        </> : <p className="an-empty">{rows?'选中一句正文，或把光标放到想标记的段落。':error?'未能读取标记':'正在读取标记…'}</p>}
      </section>
    </div>
    <div className="an-foot" role="group" aria-label="段落跳转与操作结果">
      {error ? <span role="alert">{error}</span> :
        <span role="status">{busy?'保存中…':message || (rows ? visible.length+' 条标记' : '')}</span>}
      {error && <button disabled={busy} onClick={()=>{fail('');reload(n=>n+1)}}>刷新</button>}
      <form onSubmit={e=>{
        e.preventDefault()
        if (paragraph && !busy && !draft && !chapter?.archived) onLocate({chapterId,start:paragraph.start,quote:text.slice(paragraph.start,paragraph.end),editorText:text})
      }}>
        <label>本章第 <input disabled={!!draft} aria-label="段落编号" inputMode="numeric" value={number}
          onChange={e=>setNumber(e.target.value)}/> / {spans.length} 段</label>
        <button disabled={busy || !!draft || !paragraph || chapter?.archived}>跳转</button>
      </form>
    </div>
  </dialog>
}
