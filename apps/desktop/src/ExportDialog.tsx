import { type RefObject, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { exportApi, type ExportFolder, type ExportPreview, type ExportProgress, type ExportResult } from './exportApi'
import { ExportSelection } from './ChapterPicker'
import { ExportSettings } from './ExportFields'
import { ExportReview, ExportText, useExportReview } from './ExportReview'
import { differencePosition } from './exportDifference'
import { exportEditLocation } from './exportEdit'
import { checkedFolder, checkedPreview, checkedReceipt, reviewCatalog, verifyCompleteSample } from './exportProof'
import { loadExportOptions, saveExportOptions, verbatimText } from './exportSettings'
import type { Work } from './native'
import type { ReaderLocation } from './readerEdit'
import './export-dialog.css'

// Only the author’s chapter order and name survive a trip to the editor.
// A fresh preview, folder and replacement consent are always required.
export interface TxtRecheck { chapterIds: string[]; fileStem: string }

interface Props {
  projectId: string
  work: Work
  currentId: string
  assemblySourceHash?: string
  closeNotice: string
  onClose: () => void
  recheck?: TxtRecheck
  onEdit?: (target: ReaderLocation, settings: TxtRecheck, current: () => boolean) => Promise<boolean>
}

function problem(cause: unknown) {
  return typeof cause === 'string' ? cause : cause instanceof Error ? cause.message : '操作失败，请重试。'
}

function release(folder: ExportFolder | null) {
  if (folder) void exportApi.release(folder.token).catch(() => {})
}

function TextChecksum({ sha256 }: { sha256: string }) {
  return <details className="export-checksum">
    <summary>查看 TXT 的 SHA-256</summary>
    <code dir="ltr" tabIndex={0}>{sha256}</code>
  </details>
}

// Comparing the last preview does not authorize replacement. Even when the
// bytes match, rely on the existing explicit consent and native plan checks.
function TextComparison({ preview, disabled, refresh, jumpButton, jump }: {
  preview?: ExportPreview
  disabled: boolean
  refresh: () => void
  jumpButton: RefObject<HTMLButtonElement | null>
  jump: () => void
}) {
  const state = !preview?.verbatim ? 'pending' : !preview.conflict ? 'absent' :
    !preview.existingDigest ? 'occupied' :
    preview.verbatim.sha256 === preview.existingDigest ? 'match' : 'different'
  const message = {
    pending: '正在核对同名文件…',
    absent: '未发现同名文件。',
    occupied: '无法比较文件内容。',
    match: '同名文件内容一致，无需替换。',
    different: '同名文件内容不同。改名可保留两份。',
  }[state]
  return <div className="export-comparison" data-state={state}>
    <p role="status" aria-atomic="true">
      {preview && <bdi title={preview.files[0]}>{preview.files[0]}</bdi>}
      <span>{message}</span>
    </p>
    {preview?.difference && <button ref={jumpButton} type="button" className="export-locate"
      disabled={disabled} onClick={jump}>定位首处差异</button>}
    <button type="button" disabled={disabled} aria-disabled={!preview || disabled}
      onClick={preview && !disabled ? refresh : undefined}>重新核对</button>
  </div>
}

function FileList({ files, group, open }: Pick<ExportPreview, 'files' | 'group'> & { open: (index: number) => void }) {
  const [start, setStart] = useState(0)
  return <details className="export-file-list" data-testid="export-files" open={files.length === 1 || undefined}>
    <summary>输出文件（{files.length}）</summary>
    {group && <p>{group} /</p>}
    <ul key={start}>{files.slice(start, start + 30).map((name, i) => <li key={name}>
      <button type="button" aria-label={'核对文件 ' + name} onClick={() => open(start + i)}>{name}</button>
    </li>)}</ul>
    {files.length > 30 && <nav aria-label="文件分页">
      <button type="button" disabled={!start} onClick={() => setStart(start - 30)}>上一组文件</button>
      <small>{start + 1} – {Math.min(files.length, start + 30)}</small>
      <button type="button" disabled={start + 30 >= files.length} onClick={() => setStart(start + 30)}>下一组文件</button>
    </nav>}
  </details>
}

export function ExportDialog({ projectId, work, currentId, closeNotice, onClose, assemblySourceHash, onEdit, recheck }: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const heading = useRef<HTMLHeadingElement>(null)
  const receiptHeading = useRef<HTMLHeadingElement>(null)
  const reviewButton = useRef<HTMLButtonElement>(null)
  const jumpButton = useRef<HTMLButtonElement>(null)
  const reviewList = useRef<HTMLDivElement>(null)
  const summary = useRef<HTMLParagraphElement>(null)
  const focusWarning = useRef(false)
  const titleId = useId()
  const mounted = useRef(false)
  const choosing = useRef(false)
  const returning = useRef(false)
  const composing = useRef(false)
  const activeJob = useRef<string | null>(null)
  const cancelPending = useRef<string | null>(null)
  const selectedFolder = useRef<ExportFolder | null>(null)
  const [ids, setIds] = useState(() => recheck?.chapterIds ?? work.chapters.filter(ch => !ch.archived).map(ch => ch.id))
  // Keep the author's normal settings intact while the one-off TXT mode
  // supplies the effective request. Renaming the file works in either mode.
  const [settings, setSettings] = useState(() => ({ ...loadExportOptions(), fileStem: recheck?.fileStem ?? '' }))
  const [verbatim, setVerbatim] = useState(!!recheck)
  const options = useMemo(() => verbatim ? verbatimText(settings) : settings, [settings, verbatim])
  const [folder, setFolder] = useState<ExportFolder | null>(null)
  const [attempt, setAttempt] = useState(0)
  const request = useMemo(() => ({ projectId, workId: work.id, documentId: work.documentId, revision: work.revision, chapterIds: ids, options, ...(assemblySourceHash ? {assemblySourceHash} : {}) }),
    [projectId, work.id, work.documentId, work.revision, ids, options, assemblySourceHash])
  const query = useMemo(() => ({ request, folder, attempt }), [request, folder, attempt])
  const [answer, setAnswer] = useState<{ query: typeof query; value?: ExportPreview; error?: string }>()
  const [confirmation, setConfirmation] = useState<ExportPreview>()
  const [picking, setPicking] = useState(false)
  const [editing, setEditing] = useState(false)
  const [inComposition, setComposition] = useState(false)
  const [job, setJob] = useState('')
  const [cancelling, setCancelling] = useState(false)
  const [progress, setProgress] = useState<ExportProgress>()
  const [result, setResult] = useState<ExportResult>()
  const [message, setMessage] = useState('')
  const locked = picking || editing || Boolean(job)
  const preview = answer?.query === query ? answer.value : undefined
  const previewError = answer?.query === query ? answer.error : ''
  const catalog = useMemo(() => preview && reviewCatalog(preview, work.chapters), [preview, work.chapters])
  const review = useExportReview(request, preview)
  const visiblePage = useRef(review.page)
  useLayoutEffect(() => { visiblePage.current = review.page }, [review.page])
  const reviewing = !!review.position
  const confirmed = !!preview && confirmation === preview
  const canWrite = !!(preview && folder && !locked && !inComposition && (!reviewing || review.page) &&
    (!preview.conflict || (preview.existingDigest && confirmed)))
  const retry = () => { setConfirmation(undefined); setAttempt(n => n + 1) }
  function openReview(index: number) { review.setPosition({ index, page: 1 }) }
  function locateDifference() {
    const target = preview && differencePosition(preview)
    if (!target || composing.current || choosing.current || activeJob.current || returning.current) return
    jumpButton.current?.focus({ preventScroll: true })
    review.setPosition({ ...target, locate: true })
  }
  async function editDifference() {
    const page = review.page
    if (!onEdit || assemblySourceHash || !preview?.difference || !page || !folder || composing.current ||
        locked || choosing.current || activeJob.current || returning.current) return
    returning.current = true
    setEditing(true)
    setMessage('')
    setConfirmation(undefined)
    const current = () => mounted.current && !!dialog.current?.open && returning.current && !composing.current &&
      selectedFolder.current === folder && visiblePage.current === page
    try {
      const target = exportEditLocation(work, request, preview, page)
      const ok = await onEdit(target, { chapterIds: ids, fileStem: options.fileStem }, current)
      if (!ok && mounted.current) setMessage('未能确认最新正文。请重试，若稿件已变化，请重新打开项目后核对。')
    } catch (cause) {
      if (mounted.current) setMessage(problem(cause))
    } finally {
      returning.current = false
      if (mounted.current) setEditing(false)
    }
  }
  function leaveReview() {
    if (review.error) retry()
    const back = review.position?.locate && !review.error && jumpButton.current ? jumpButton.current : reviewButton.current
    review.setPosition(undefined)
    back?.focus()
  }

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
  // A new preview also remounts the chapter list. Only entering the review
  // should take focus away from a control the author chose while waiting.
  useLayoutEffect(() => {
    if (reviewing && document.activeElement !== jumpButton.current) reviewList.current?.focus()
  }, [reviewing])
  useLayoutEffect(() => {
    if (review.error) setConfirmation(undefined)
    if (previewError && focusWarning.current) {
      focusWarning.current = false
      summary.current?.focus()
      summary.current?.scrollIntoView({ block: 'center' })
    }
  }, [review.error, previewError])

  useEffect(() => {
    if (!ids.length || result || inComposition || answer?.query === query) return
    let current = true
    const timer = window.setTimeout(() => {
      void exportApi.preview(query.request, query.folder?.token ?? null).then(async value => {
        if (!current) return
        const plan = checkedPreview(value, query.request, !!query.folder)
        await verifyCompleteSample(plan)
        if (current) setAnswer({ query, value: plan })
      }).catch(cause => { if (current) setAnswer({ query, error: problem(cause) }) })
    }, 170)
    return () => { current = false; window.clearTimeout(timer) }
  }, [query, ids.length, result, inComposition, answer])

  useEffect(() => {
    let current = true
    const subscription = exportApi.listen(next => {
      if (current && activeJob.current && activeJob.current === next?.jobId &&
          Number.isSafeInteger(next.total) && Number.isSafeInteger(next.completed) &&
          next.completed >= 0 && next.completed <= next.total && typeof next.message === 'string') setProgress(next)
    })
    void subscription.catch(() => {})
    return () => { current = false; void subscription.then(stop => stop()).catch(() => {}) }
  }, [])

  async function choose() {
    if (composing.current || activeJob.current || choosing.current || returning.current) return
    choosing.current = true
    setPicking(true)
    setConfirmation(undefined)
    setMessage('')
    try {
      const next = await exportApi.choose()
      if (!mounted.current) { release(next); return }
      if (next) {
        try { checkedFolder(next) }
        catch (cause) {
          if (selectedFolder.current?.token !== next.token) release(next)
          throw cause
        }
        if (selectedFolder.current?.token !== next.token) release(selectedFolder.current)
        selectedFolder.current = next
        setFolder(next)
      }
    } catch (cause) {
      // A rejected destination must not leave a previous write plan active.
      if (mounted.current) {
        release(selectedFolder.current)
        selectedFolder.current = null
        setFolder(null)
        setMessage(problem(cause))
      }
    }
    finally { choosing.current = false; if (mounted.current) setPicking(false) }
  }

  async function write() {
    if (composing.current || !canWrite || !preview || !folder || activeJob.current || choosing.current || returning.current) return
    const jobId = crypto.randomUUID()
    activeJob.current = jobId
    setJob(jobId)
    setProgress(undefined)
    setCancelling(false)
    setMessage('')
    try {
      const receipt = await exportApi.write(request, folder.token, preview.sourceHash,
        confirmed ? preview.existingDigest : null, jobId)
      if (!mounted.current || activeJob.current !== jobId) return
      try {
        setResult(checkedReceipt(receipt, jobId, folder, preview, request))
        saveExportOptions(options)
      } catch (cause) {
        // The native job may already have published. Never infer success or
        // retry a write automatically when the receipt cannot be matched.
        review.setPosition(undefined)
        setConfirmation(undefined)
        focusWarning.current = true
        setAnswer({ query, error: problem(cause) })
      }
    } catch (cause) {
      if (mounted.current) { setMessage(problem(cause)); retry() }
    } finally {
      activeJob.current = null
      if (mounted.current) setJob('')
    }
  }

  async function cancel() {
    if (!activeJob.current || cancelling || cancelPending.current === activeJob.current) return
    const id = activeJob.current
    cancelPending.current = id
    setCancelling(true)
    try {
      if (!await exportApi.cancel(id) && activeJob.current === id && mounted.current) {
        setCancelling(false)
        setMessage('任务正在切换阶段，请稍候。')
      }
    } catch (cause) {
      if (activeJob.current === id && mounted.current) { setMessage(problem(cause)); setCancelling(false) }
    } finally {
      if (cancelPending.current === id) cancelPending.current = null
    }
  }

  const close = () => { if (!composing.current && !activeJob.current && !choosing.current && !returning.current) onClose() }
  return <dialog ref={dialog} className="export-dialog" aria-labelledby={titleId}
    onCompositionStartCapture={() => { composing.current = true; setComposition(true) }}
    onCompositionEndCapture={() => { composing.current = false; setComposition(false) }}
    onPointerDownCapture={e => {
      if (composing.current && (e.target as HTMLElement).closest('button,select,summary,input[type=checkbox],[role=listbox]')) {
        e.stopPropagation()
        e.preventDefault()
      }
    }}
    onClickCapture={e => {
      if (composing.current && (e.target as HTMLElement).closest('button,select,summary,input[type=checkbox],[role=listbox]')) {
        e.stopPropagation()
        e.preventDefault()
      }
    }}
    onCancel={event => {
      event.preventDefault()
      if (composing.current || activeJob.current || choosing.current || returning.current) return
      if (!result && reviewing) leaveReview()
      else close()
    }}
    onKeyDownCapture={event => {
      if (event.key !== 'Escape') return
      const ignore = event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229 ||
        composing.current || event.repeat || activeJob.current || choosing.current || returning.current
      if (!ignore && (result || !reviewing)) return
      // After several Esc presses Chromium may send a non-cancelable
      // dialog cancel event. Handle review navigation before that default.
      event.preventDefault()
      event.stopPropagation()
      if (!ignore) leaveReview()
    }}>
    <header className="export-head">
      <div><h2 ref={heading} tabIndex={-1} id={titleId}>导出作品</h2><p title={work.title}>{work.title}</p></div>
      <div className="export-head-actions">
        {!result && <button ref={reviewButton} type="button" disabled={(!reviewing && !preview) || locked}
          onClick={() => reviewing ? leaveReview() : openReview(0)}>{reviewing ? '返回设置' : '交稿核对'}</button>}
        <button type="button" onClick={close} disabled={locked}>关闭</button>
      </div>
    </header>
    {result ? <section className="export-receipt" aria-live="polite">
      <h3 ref={receiptHeading} tabIndex={-1}>导出完成</h3>
      <p>已写入 {result.count} 个文件，共 {result.bytes.toLocaleString()} 字节。</p>
      {verbatim && <p>原样拼接正文 · UTF-8 TXT，章间未添加字符。</p>}
      <p className="export-path">{result.path}</p>
      {result.verbatim && <TextChecksum sha256={result.verbatim.sha256} />}
      {result.recoveryPath && <p className="export-backup">替换前的文件保存在<br/>{result.recoveryPath}</p>}
      <button type="button" onClick={() => { void exportApi.reveal(result.jobId).catch(cause => {
        if (mounted.current) setMessage(problem(cause))
      }) }}>打开所在文件夹</button>
    </section> : <>
      <fieldset className="export-body" hidden={reviewing} disabled={locked || reviewing}>
        <section className="export-chapters" aria-label="导出章节">
          <ExportSelection chapters={work.chapters} currentId={currentId} ids={ids} onChange={setIds} />
        </section>
        <div className="export-config">
          <section>
            <ExportSettings options={options} onVerbatim={setVerbatim}
              onChange={patch => setSettings(current => ({ ...current, ...patch }))} />
          </section>
          <section className="export-proof"><h3>导出预览</h3>
            <p ref={summary} tabIndex={-1} data-testid="export-summary" data-source-hash={preview?.sourceHash} data-group={preview?.group}
              role={previewError ? 'alert' : 'status'}>{!ids.length ? '请选择章节。' : previewError ||
              (preview ? `${preview.chapters} 章 · ${preview.characters.toLocaleString()} 字符 · ${preview.files.length} 个文件` : '正在生成预览…')}
              {preview?.verbatim && <> · <span data-testid="verbatim-bytes">{preview.verbatim.bytes.toLocaleString()} 字节</span></>}
            </p>
            {previewError && <button onClick={retry}>重新预览</button>}
            {preview && catalog && <>
              {verbatim && !preview.truncated && !preview.sample && <p className="export-review-hint">
                所选章节的正文都为空，将导出 0 字节的 TXT 文件。
              </p>}
              {(!!catalog.empty.length || !!catalog.duplicates.length) && <p className="export-review-hint">
                {[catalog.empty.length ? catalog.empty.length + ' 个空章' : '', catalog.duplicates.length ?
                  catalog.duplicates.length + ' 个同名章节' : ''].filter(Boolean).join(' · ')}，仍按所选顺序导出。
              </p>}
              <FileList files={preview.files} group={preview.group} open={openReview} />
              {preview.verbatim && <TextChecksum sha256={preview.verbatim.sha256} />}
              <pre tabIndex={0} aria-label="正文预览" data-testid="export-sample"><ExportText text={preview.sample} /></pre>
              {options.bom && <small>导出的 TXT 文件含 UTF-8 BOM，预览中不显示该标记。</small>}
              {preview.truncated && <small>{preview.group ? '此处展示第一份文件的开头。' : '此处展示正文开头。'}可在「交稿核对」逐章查看。</small>}
            </>}
          </section>
        </div>
      </fieldset>
      {review.position && (preview && catalog && catalog.rows[review.position.index] ?
        <ExportReview list={reviewList} jumpButton={jumpButton} catalog={catalog} preview={preview} request={request} folder={folder?.path}
          position={review.position} page={review.page} error={review.error} locked={locked} composing={inComposition}
          edit={onEdit && !assemblySourceHash ? editDifference : undefined}
          change={review.setPosition} retry={retry} /> :
        <section className="export-proof export-review-wait">
          {previewError || catalog ? <><p role="alert">{previewError || '章节顺序已变化，请返回设置重新选择。'}</p>
            {previewError && <button type="button" onClick={retry} disabled={locked}>重新预览</button>}</> :
            <p role="status">正在核对交稿目录…</p>}
        </section>)}
      <footer className="export-footer">
        <div className="export-destination"><span>目标目录</span>
          <span className="export-path" title={folder?.path}>{folder?.path ?? '尚未选择文件夹'}</span>
          <button disabled={locked} onClick={choose}>选择文件夹</button>
        </div>
        {verbatim && folder && ids.length > 0 && !job && !previewError &&
          <TextComparison preview={preview} jumpButton={jumpButton} jump={locateDifference}
            disabled={locked || inComposition} refresh={() => {
              setMessage('')
              retry()
            }} />}
        {preview?.conflict && (preview.existingDigest ? <label className="export-conflict">
          <input type="checkbox" checked={confirmed} disabled={locked}
            onChange={e => setConfirmation(e.target.checked ? preview : undefined)} />确认替换现有文件
        </label> : <p className="export-conflict" role="alert">目标名称已被占用。请更改文件名或选择其他文件夹。</p>)}
        <div className="export-actions">
          {confirmed && !job && <small>将在同一目录保留原文件的 .bak 副本。</small>}
          {job && <div className="export-progress" role="status"><progress
            value={progress?.total ? progress.completed : undefined} max={progress?.total || 1}/>
            <span>{cancelling ? '正在取消…' : progress && progress.completed === progress.total ?
              '正在核对导出结果…' : progress?.message || '正在导出…'}</span></div>}
          {job ? <button disabled={cancelling} onClick={cancel}>取消导出</button> :
            <button className="export-primary" disabled={!canWrite} onClick={write}>开始导出</button>}
        </div>
      </footer>
    </>}
    {(closeNotice || editing) && <p className="export-notice" role="status">{closeNotice || '正在核对最新正文…'}</p>}
    {message && <p className="export-error" role="alert">{message}</p>}
  </dialog>
}
