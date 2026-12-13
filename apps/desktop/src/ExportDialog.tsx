import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { exportApi, type ExportFolder, type ExportPreview, type ExportProgress, type ExportResult } from './exportApi'
import { ExportSelection } from './ChapterPicker'
import { ExportSettings } from './ExportFields'
import { loadExportOptions, saveExportOptions } from './exportSettings'
import type { Work } from './native'
import './export-dialog.css'

interface Props {
  projectId: string
  work: Work
  currentId: string
  assemblySourceHash?: string
  closeNotice: string
  onClose: () => void
}

function problem(cause: unknown) {
  return typeof cause === 'string' ? cause : cause instanceof Error ? cause.message : '操作失败，请重试。'
}

function release(folder: ExportFolder | null) {
  if (folder) void exportApi.release(folder.token).catch(() => {})
}

function FileList({ files, group }: Pick<ExportPreview, 'files' | 'group'>) {
  const [limit, setLimit] = useState(30)
  return <details className="export-file-list" data-testid="export-files" open={files.length === 1 || undefined}>
    <summary>输出文件（{files.length}）</summary>
    {group && <p>{group} /</p>}
    <ul>{files.slice(0, limit).map(name => <li key={name}>{name}</li>)}</ul>
    {files.length > limit && <button type="button" onClick={() => setLimit(limit + 30)}>显示更多文件</button>}
  </details>
}

export function ExportDialog({ projectId, work, currentId, closeNotice, onClose, assemblySourceHash }: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const heading = useRef<HTMLHeadingElement>(null)
  const receiptHeading = useRef<HTMLHeadingElement>(null)
  const titleId = useId()
  const mounted = useRef(false)
  const choosing = useRef(false)
  const composing = useRef(false)
  const activeJob = useRef<string | null>(null)
  const selectedFolder = useRef<ExportFolder | null>(null)
  const [ids, setIds] = useState(() => work.chapters.filter(ch => !ch.archived).map(ch => ch.id))
  const [options, setOptions] = useState(loadExportOptions)
  const [folder, setFolder] = useState<ExportFolder | null>(null)
  const [attempt, setAttempt] = useState(0)
  const request = useMemo(() => ({ projectId, workId: work.id, documentId: work.documentId, revision: work.revision, chapterIds: ids, options, ...(assemblySourceHash ? {assemblySourceHash} : {}) }),
    [projectId, work.id, work.documentId, work.revision, ids, options, assemblySourceHash])
  const query = useMemo(() => ({ request, folder, attempt }), [request, folder, attempt])
  const [answer, setAnswer] = useState<{ query: typeof query; value?: ExportPreview; error?: string }>()
  const [confirmation, setConfirmation] = useState<ExportPreview>()
  const [picking, setPicking] = useState(false)
  const [inComposition, setComposition] = useState(false)
  const [job, setJob] = useState('')
  const [cancelling, setCancelling] = useState(false)
  const [progress, setProgress] = useState<ExportProgress>()
  const [result, setResult] = useState<ExportResult>()
  const [message, setMessage] = useState('')
  const locked = picking || Boolean(job)
  const preview = answer?.query === query ? answer.value : undefined
  const previewError = answer?.query === query ? answer.error : ''
  const confirmed = !!preview && confirmation === preview
  const canWrite = !!(preview && folder && !locked && !inComposition && (!preview.conflict || (preview.existingDigest && confirmed)))

  useLayoutEffect(() => {
    mounted.current = true
    const element = dialog.current!
    element.showModal()
    heading.current?.focus()
    return () => {
      mounted.current = false
      element.close()
      release(selectedFolder.current)
      selectedFolder.current = null
      if (activeJob.current) void exportApi.cancel(activeJob.current).catch(() => {})
    }
  }, [])

  useLayoutEffect(() => {
    if (result) receiptHeading.current?.focus()
  }, [result])

  useEffect(() => {
    if (!ids.length || result || inComposition) return
    let current = true
    const timer = window.setTimeout(() => {
      void exportApi.preview(query.request, query.folder?.token ?? null).then(
        value => { if (current) setAnswer({ query, value }) },
        cause => { if (current) setAnswer({ query, error: problem(cause) }) },
      )
    }, 170)
    return () => { current = false; window.clearTimeout(timer) }
  }, [query, ids.length, result, inComposition])

  useEffect(() => {
    let current = true
    const subscription = exportApi.listen(next => {
      if (current && activeJob.current === next.jobId) setProgress(next)
    })
    void subscription.catch(() => {})
    return () => { current = false; void subscription.then(stop => stop()).catch(() => {}) }
  }, [])

  async function choose() {
    if (composing.current || activeJob.current || choosing.current) return
    choosing.current = true
    setPicking(true)
    setMessage('')
    try {
      const next = await exportApi.choose()
      if (!mounted.current) { release(next); return }
      if (next) {
        if (selectedFolder.current?.token !== next.token) release(selectedFolder.current)
        selectedFolder.current = next
        setFolder(next)
      }
    } catch (cause) { if (mounted.current) setMessage(problem(cause)) }
    finally { choosing.current = false; if (mounted.current) setPicking(false) }
  }

  async function write() {
    if (composing.current || !canWrite || !preview || !folder || activeJob.current || choosing.current) return
    const jobId = crypto.randomUUID()
    activeJob.current = jobId
    setJob(jobId)
    setProgress(undefined)
    setCancelling(false)
    setMessage('')
    try {
      const receipt = await exportApi.write(request, folder.token, preview.sourceHash,
        confirmed ? preview.existingDigest : null, jobId)
      if (mounted.current) { setResult(receipt); saveExportOptions(options) }
    } catch (cause) {
      if (mounted.current) { setMessage(problem(cause)); setAttempt(n => n + 1) }
    } finally {
      activeJob.current = null
      if (mounted.current) setJob('')
    }
  }

  async function cancel() {
    if (!activeJob.current || cancelling) return
    const id = activeJob.current
    setCancelling(true)
    try {
      if (!await exportApi.cancel(id) && activeJob.current === id && mounted.current) {
        setCancelling(false)
        setMessage('任务正在切换阶段，请稍候。')
      }
    } catch (cause) {
      if (activeJob.current === id && mounted.current) { setMessage(problem(cause)); setCancelling(false) }
    }
  }

  const close = () => { if (!composing.current && !activeJob.current && !choosing.current) onClose() }
  return <dialog ref={dialog} className="export-dialog" aria-labelledby={titleId}
    onCompositionStartCapture={() => { composing.current = true; setComposition(true) }}
    onCompositionEndCapture={() => { composing.current = false; setComposition(false) }}
    onPointerDownCapture={e => {
      if (composing.current && (e.target as HTMLElement).closest('button,select,summary,input[type=checkbox]')) {
        e.stopPropagation()
        e.preventDefault()
      }
    }}
    onClickCapture={e => {
      if (composing.current && (e.target as HTMLElement).closest('button,select,summary,input[type=checkbox]')) {
        e.stopPropagation()
        e.preventDefault()
      }
    }}
    onCancel={event => { event.preventDefault(); close() }}
    onKeyDownCapture={event => {
      if ((event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) && event.key === 'Escape') {
        event.preventDefault()
        event.stopPropagation()
      }
    }}>
    <header className="export-head">
      <div><h2 ref={heading} tabIndex={-1} id={titleId}>导出作品</h2><p title={work.title}>{work.title}</p></div>
      <button type="button" onClick={close} disabled={locked}>关闭</button>
    </header>
    {result ? <section className="export-receipt" aria-live="polite">
      <h3 ref={receiptHeading} tabIndex={-1}>导出完成</h3>
      <p>已写入 {result.count} 个文件，共 {result.bytes.toLocaleString()} 字节。</p>
      <p className="export-path">{result.path}</p>
      {result.recoveryPath && <p className="export-backup">替换前的文件保存在<br/>{result.recoveryPath}</p>}
      <button type="button" onClick={() => { void exportApi.reveal(result.jobId).catch(cause => {
        if (mounted.current) setMessage(problem(cause))
      }) }}>打开所在文件夹</button>
    </section> : <>
      <fieldset className="export-body" disabled={locked}>
        <section className="export-chapters" aria-label="导出章节">
          <ExportSelection chapters={work.chapters} currentId={currentId} ids={ids} onChange={setIds} />
        </section>
        <div className="export-config">
          <section><h3>文件设置</h3><ExportSettings options={options} onChange={setOptions} /></section>
          <section className="export-proof"><h3>导出预览</h3>
            <p data-testid="export-summary" data-source-hash={preview?.sourceHash} data-group={preview?.group}
              role={previewError ? 'alert' : 'status'}>{!ids.length ? '请选择章节。' : previewError ||
              (preview ? `${preview.chapters} 章 · ${preview.characters.toLocaleString()} 字符 · ${preview.files.length} 个文件` : '正在生成预览…')}</p>
            {previewError && <button onClick={() => setAttempt(n => n + 1)}>重新预览</button>}
            {preview && <><FileList files={preview.files} group={preview.group} />
              <pre tabIndex={0} aria-label="正文预览" data-testid="export-sample">{preview.sample}</pre>
              {preview.truncated && <small>此处仅展示正文节选。</small>}
            </>}
          </section>
        </div>
      </fieldset>
      <footer className="export-footer">
        <div className="export-destination"><span>目标目录</span>
          <span className="export-path" title={folder?.path}>{folder?.path ?? '尚未选择文件夹'}</span>
          <button disabled={locked} onClick={choose}>选择文件夹</button>
        </div>
        {preview?.conflict && (preview.existingDigest ? <label className="export-conflict">
          <input type="checkbox" checked={confirmed} disabled={locked}
            onChange={e => setConfirmation(e.target.checked ? preview : undefined)} />确认替换现有文件
        </label> : <p className="export-conflict" role="alert">目标名称已被占用。请更改文件名或选择其他文件夹。</p>)}
        <div className="export-actions">
          {confirmed && !job && <small>将在同一目录保留原文件的 .bak 副本。</small>}
          {job && <div className="export-progress" role="status"><progress
            value={progress?.total ? progress.completed : undefined} max={progress?.total || 1}/>
            <span>{cancelling ? '正在取消…' : progress?.message || '正在导出…'}</span></div>}
          {job ? <button disabled={cancelling} onClick={cancel}>取消导出</button> :
            <button className="export-primary" disabled={!canWrite} onClick={write}>开始导出</button>}
        </div>
      </footer>
    </>}
    {closeNotice && <p className="export-notice" role="status">{closeNotice}</p>}
    {message && <p className="export-error" role="alert">{message}</p>}
  </dialog>
}
