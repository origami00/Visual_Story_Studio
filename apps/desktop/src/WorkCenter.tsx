import { useEffect, useId, useMemo, useRef, useState } from 'react'
import { chapterTitleError, trimChapterTitle } from './chapterLabels'
import { Icon } from './Icons'
import { explain, type Project } from './native'
import { stamp } from './settings'
import { Dialog } from './UI'
import { descriptionError, worksApi, type WorkSummary } from './worksApi'
import './work-center.css'

type Props = {
  initialRows?:WorkSummary[]
  initialWorkId?:string
  project: Project
  onOpen: (id: string) => void
  onCreate: () => void
  onImport?: () => void
  onBackup: () => void
  onRelations?: () => void
  onChanged: () => Promise<void>
}
type Operation = 'rename' | 'archive' | 'restore'
type Edit = { kind: Operation; row: WorkSummary }
const labels = { rename: '编辑作品', archive: '归档作品', restore: '恢复作品' }

export function WorkCenter({ project, initialRows,initialWorkId,onOpen, onCreate, onImport, onBackup, onRelations, onChanged }: Props) {
  const [rows, setRows] = useState<WorkSummary[]>(initialRows??[])
  const [archived, setArchived] = useState(false)
  const [query, setQuery] = useState('')
  const [version, refresh] = useState(0)
  const [loading, setLoading] = useState(!initialRows)
  const [error, setError] = useState('')
  const [syncError, setSyncError] = useState('')
  const [edit, setEdit] = useState<Edit | null>(null)
  const [notice, setNotice] = useState('')
  const activeIds = useMemo(() => new Set(project.works.map(row => row.id)), [project.works])
  const heading = useId()
  const seeded=useRef(!!initialRows)
  useEffect(() => {
    if(seeded.current){seeded.current=false;return}
    let live = true
    setLoading(true)
    setError('')
    worksApi.list(project.id).then(data => { if (live) setRows(data) })
      .catch(e => { if (live) setError(explain(e)) })
      .finally(() => { if (live) setLoading(false) })
    return () => { live = false }
  }, [project.id, project.works, version])

  const filtered = useMemo(() => {
    const term = query.trim().toLowerCase()
    return rows.filter(row => row.archived === archived &&
      (row.title.toLowerCase().includes(term) || row.description.toLowerCase().includes(term)))
  }, [rows, query, archived])
  async function sync() {
    try {
      await onChanged()
      setSyncError('')
    } catch (e) {
      setSyncError('作品变更已保存，重新载入项目失败。' + explain(e))
    }
    refresh(v => v + 1)
  }
  async function changed(row: WorkSummary) {
    setRows(current => current.map(item => item.id === row.id ? row : item))
    setNotice('已' + (edit?.kind === 'rename' ? '更新作品' : row.archived ? '归档作品' : '恢复作品') + '《' + row.title + '》。')
    await sync()
    setEdit(null)
  }
  return <main className="overview scroll work-center" aria-labelledby={heading}>
    <div className="overview-content">
      <div className="overview-head"><Icon name="folderOpen" size={24}/><h1 id={heading}>{project.title}</h1>
        <span className="spacer"/><button type="button" className="work-backup" onClick={onBackup}><Icon name="download"/>备份项目</button>
        {onImport && <button type="button" className="work-backup" onClick={onImport}><Icon name="document"/>导入文稿</button>}
        <button type="button" className="primary" onClick={onCreate}><Icon name="plus"/>新建作品</button>
      </div>
      <div className="project-location" title={project.path}>项目位置　{project.path}</div>
      <div className="work-tools">
        <div role="group" aria-label="作品状态">{[false, true].map(state =>
          <button type="button" key={String(state)} aria-pressed={archived === state} onClick={() => setArchived(state)}>
            {state ? '已归档' : '活跃作品'}</button>)}</div>
        {onRelations&&<button type="button" className="work-backup" disabled={!!edit} onClick={onRelations}><Icon name="graph"/>作品关系</button>}
        <input type="search" aria-label="搜索作品" placeholder="搜索名称或简介" value={query} onChange={e => setQuery(e.target.value)}/>
      </div>
      {syncError && <p className="work-feedback" role="alert">{syncError} <button onClick={() => void sync()}>重新载入项目</button></p>}
      <div role="status" className="work-notice">{notice}</div>
      {error ? <p className="work-feedback" role="alert">{error} <button onClick={() => refresh(v => v + 1)}>重试</button></p> :
        loading ? <p role="status" className="work-feedback">正在读取作品…</p> :
        !filtered.length ? <p className="work-feedback">{query.trim() ? '没有匹配的作品。' :
          archived ? '没有已归档的作品。' : '暂无活跃作品。可新建作品，或从“已归档”恢复。'}</p> :
        <ul className="work-list" aria-label={archived ? '已归档作品' : '活跃作品'}>{filtered.map(row =>
          <li key={row.id} data-work-id={row.id} data-entity-kind="work" data-entity-id={row.id} aria-current={row.id===initialWorkId?true:undefined}>
            <div className="work-description">
              <strong><Icon name="document"/><span data-search-field="title">{row.title}</span></strong>
              {row.description && <p className="work-summary" data-search-field="description" title={row.description}>{row.description}</p>}
              <small>{row.archived ? '已归档' : '活跃'} · {row.chapterCount == null ? '章数未知' : row.chapterCount + ' 章'} · {row.characterCount == null ? '字数未知' : row.characterCount.toLocaleString('zh-CN') + ' 字'}</small>
              <small>更新于 {stamp(row.updatedAt, true)}</small>
            </div>
            <div className="work-actions">
              {!archived && <button type="button" disabled={!row.documentId || !activeIds.has(row.id) || !!syncError}
                onClick={() => { if (row.documentId) onOpen(row.documentId) }}>打开</button>}
              <button type="button" onClick={() => setEdit({ kind: 'rename', row })}>编辑作品</button>
              <button type="button" onClick={() => setEdit({ kind: archived ? 'restore' : 'archive', row })}>{archived ? '恢复' : '归档'}</button>
            </div>
          </li>)}</ul>}
    </div>
    {edit && <WorkAction edit={edit} projectId={project.id} dismiss={() => setEdit(null)} changed={changed}/>}
  </main>
}

function WorkAction({ edit: { kind, row }, projectId, dismiss, changed }: {
  edit: Edit; projectId: string; dismiss: () => void; changed: (row: WorkSummary) => Promise<void>
}) {
  const [name, setName] = useState(row.title)
  const [description, setDescription] = useState(row.description)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const composing = useRef(false)
  const submitting = useRef(false)
  const retry = useRef<{ name: string; description: string; command: string } | null>(null)
  const invalid = kind === 'rename' ? chapterTitleError(name).replaceAll('章节', '作品') : ''
  const invalidDescription = kind === 'rename' ? descriptionError(description) : ''
  const disabled = busy || !!invalid || !!invalidDescription || (kind === 'rename' && trimChapterTitle(name) === row.title && description === row.description)
  async function submit() {
    if (disabled || composing.current || submitting.current) return
    submitting.current = true
    setBusy(true)
    setError('')
    try {
      if (retry.current?.name !== name || retry.current.description !== description) {
        retry.current = { name, description, command: crypto.randomUUID() }
      }
      const command = retry.current.command
      const result = kind === 'rename'
        ? await worksApi.update(projectId, row.id, row.updatedAt, command, name, description)
        : await worksApi.setArchived(projectId, row.id, row.updatedAt, command, kind === 'archive')
      await changed(result)
    } catch (e) {
      setError(explain(e))
    } finally {
      submitting.current = false
      setBusy(false)
    }
  }
  function close() { if (!submitting.current && !composing.current) dismiss() }
  return <Dialog title={labels[kind]} close={close} busy={busy} error={error}>
    {kind === 'rename' ? <><label className="form-row"><span>作品名称</span><input value={name} autoComplete="off"
      aria-invalid={!!invalid} disabled={busy} onFocus={e => e.target.select()}
      onCompositionStart={() => { composing.current = true }} onCompositionEnd={() => { composing.current = false }}
      onKeyDown={e => {
        if (e.key === 'Enter' && !e.repeat && !e.nativeEvent.isComposing && e.nativeEvent.keyCode !== 229) {
          e.preventDefault()
          void submit()
        }
      }} onChange={e => { setError(''); setName(e.target.value) }}/></label>
      <label className="form-row"><span>作品简介</span><textarea className="work-description-input" value={description} rows={4} aria-invalid={!!invalidDescription}
        disabled={busy} onCompositionStart={() => { composing.current = true }} onCompositionEnd={() => { composing.current = false }}
        onChange={e => { setError(''); setDescription(e.target.value) }}/></label></>
      : <p>{kind === 'archive' ? '归档《' + row.title + '》？正文和章节将保留，可在“已归档”中恢复。'
        : '恢复《' + row.title + '》到活跃作品列表？'}</p>}
    {invalid && <p className="form-error" role="alert">{invalid}</p>}
    {invalidDescription && <p className="form-error" role="alert">{invalidDescription}</p>}
    <div className="actions">
      <button type="button" data-initial disabled={busy} onClick={close}>取消</button>
      <button type="button" className={kind === 'archive' ? 'danger' : 'primary'} disabled={disabled}
        onPointerDown={e => { if (composing.current) e.preventDefault() }}
        onClick={() => void submit()}>{kind === 'rename' ? '保存修改' : labels[kind]}</button>
    </div>
  </Dialog>
}
