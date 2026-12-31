import { invoke } from '@tauri-apps/api/core'
import { useId, useLayoutEffect, useRef, useState, type MouseEvent } from 'react'
import { ExportSelection } from './ChapterPicker'
import { AdoptionDialog } from './AdoptionDialog'
import type { AdoptionEdit } from './adoptionEdit'
import { planFileRewrite } from './fileAdoption'
import { exportChapters } from './exportSelection'
import { FileCompareDirectory, type DirectorySelection } from './FileCompareDirectory'
import { FileComparePreview, type ComparisonResult } from './FileComparePreview'
import { openDifference } from './fileDirectoryModel'
import { checkedComparison, checkedExpansion, nextDifferenceLimit } from './fileCompareModel'
import { beginReview, expandReview, reviewChoices, type FileReview, type ReviewPoint } from './fileCompareReview'
import { fileCompareSource, verifyFileCompare } from './fileCompareSource'
import { Icon } from './Icons'
import { checkedSource, type Snapshot } from './manuscriptImport/model'
import { explain, native, type Project, type Work } from './native'
import type { ReaderLocation } from './readerEdit'
import './file-compare.css'

export interface FileRecheck {
  chapterIds: string[]
  copy?: ReviewPoint & { reference: Snapshot; selection?: DirectorySelection }
}

type ReviewResult = ComparisonResult & { reused: boolean; review: FileReview; selection?: DirectorySelection }

interface Props {
  project: Project
  work: Work
  currentId: string
  closeNotice: string
  recheck?: FileRecheck
  onResume: () => void
  onClose: () => void
  onEdit: (target: ReaderLocation, plan: FileRecheck, current: () => boolean) => Promise<boolean>
  onAdopt: (edit: AdoptionEdit, plan: FileRecheck, current: () => boolean) => Promise<boolean>
}

const stages = {
  picking: '正在读取对照稿…', comparing: '正在逐字对照…',
  expanding: '正在展开后续差异…', editing: '正在核对已保存正文…',
}
type Stage = keyof typeof stages
type Job = { stage: Stage; worker?: Worker }
const inactive = '未能确认最新正文。请重试，若稿件已变化，请重新打开项目后核对。'
const unavailable = '暂时无法计算差异，请重新选择稿件。'
const unchanged = '未能展开后续差异，仍显示上次结果。请重试。'

export function FileCompareDialog({ project, work, currentId, closeNotice, recheck, onResume, onClose, onEdit, onAdopt }: Props) {
  const titleId = useId()
  const dialog = useRef<HTMLDialogElement>(null)
  const heading = useRef<HTMLHeadingElement>(null)
  const picker = useRef<HTMLButtonElement>(null)
  const retryEdit = useRef<HTMLButtonElement | null>(null)
  const composing = useRef(false)
  const active = useRef<Job | null>(null)
  const [pending, setPending] = useState<Stage>()
  const [error, setError] = useState('')
  const [message, setMessage] = useState('')
  const [ids, setIds] = useState(() => recheck?.chapterIds ?? exportChapters(work.chapters).map(c => c.id))
  const [keep, setKeep] = useState(!!recheck?.copy)
  const [result, setResult] = useState<ReviewResult>()
  const [proposal, setProposal] = useState<{ edit: AdoptionEdit; mode: 'adopt' | 'rewrite' }>()
  const [directory, setDirectory] = useState(false)
  const focusChoice = useRef(false)
  const busy = () => composing.current || !!active.current || !!proposal
  const blocked = () => busy() || directory
  const current = (job: Job) => active.current === job && !!dialog.current?.open
  function start(stage: Stage): Job {
    const job = { stage }
    active.current = job
    setPending(stage)
    setError('')
    setMessage('')
    return job
  }
  function finish(job: Job, problem = '') {
    if (!current(job)) return
    job.worker?.terminate()
    active.current = null
    setPending(undefined)
    setError(problem)
  }
  function stop() {
    const job = active.current
    if (!job || (job.stage !== 'comparing' && job.stage !== 'expanding') || composing.current) return
    finish(job)
    setMessage(job.stage === 'expanding' ? '已取消展开，仍显示上次结果。' : '已取消对照。')
  }
  function close() {
    if (!blocked()) onClose()
  }

  useLayoutEffect(() => {
    const node = dialog.current!
    node.showModal()
    heading.current?.focus()
    // Consume the handoff once. Recheck all decisions against the fresh diff.
    if (recheck?.copy) {
      onResume()
      void compare(recheck.copy)
    }
    function escape(event: KeyboardEvent) {
      if (!node.open || event.key !== 'Escape' || !(event.target instanceof Node) ||
          (event.target !== document.body && !node.contains(event.target))) return
      if (!blocked() && !event.repeat && !event.isComposing && event.keyCode !== 229) return
      event.preventDefault()
      event.stopPropagation()
      if (!event.repeat && !event.isComposing && event.keyCode !== 229) stop()
    }
    document.addEventListener('keydown', escape, true)
    return () => {
      document.removeEventListener('keydown', escape, true)
      active.current?.worker?.terminate()
      active.current = null
      node.close()
    }
  }, [])
  useLayoutEffect(() => {
    if (pending) return
    if (document.activeElement === document.body) {
      const button = retryEdit.current
      const target = button?.isConnected ? button : picker.current
      target?.focus({ preventScroll: true })
    }
    retryEdit.current = null
  }, [pending])
  useLayoutEffect(() => {
    if (directory || !focusChoice.current) return
    focusChoice.current = false
    dialog.current?.querySelector<HTMLElement>('[data-review-focus]')?.focus({ preventScroll: true })
  }, [directory])

  function change(next: string[]) {
    if (blocked()) return
    setResult(undefined)
    setError('')
    setMessage('')
    setKeep(false)
    setIds(next)
  }

  // Expansion keeps the current view intact until the new alignment and
  // the saved manuscript have both been checked. Never open the picker here.
  function calculate(job: Job, { source, reference }: Pick<ComparisonResult, 'source' | 'reference'>,
    copy?: FileRecheck['copy'], previous?: ReviewResult) {
    const limit = previous ? nextDifferenceLimit(previous) : copy?.limit
    const problem = previous ? unchanged : unavailable
    const worker = job.worker = new Worker(new URL('./fileCompare.worker.ts', import.meta.url), { type: 'module' })
    worker.onerror = event => { event.preventDefault(); finish(job, problem) }
    worker.addEventListener('messageerror', () => finish(job, problem))
    worker.onmessage = async ({ data }: MessageEvent<unknown>) => {
      if (!current(job)) return
      worker.onmessage = null
      worker.terminate()
      let checked
      try {
        checked = previous ? checkedExpansion(previous, data, source.text, reference.text)
          : checkedComparison(data, source.text, reference.text, limit)
      } catch (cause) {
        return finish(job, previous ? unchanged : explain(cause))
      }
      try {
        const fresh = await native.refreshProject(project.id)
        if (!current(job)) return
        verifyFileCompare(project, work, currentId, fresh)
        if (previous) {
          const expanded = { ...previous, ...checked }
          setResult({ ...expanded, review: expandReview(expanded, previous.review) })
          setMessage(checked.truncated ? '已展开到第 ' + checked.ranges.length + ' 处，末段仍含多处差异。'
            : '已展开全部 ' + checked.ranges.length + ' 处差异。')
        } else {
          const comparison = { ...checked, source, reference }
          setResult({ ...comparison, reused: !!copy, review: beginReview(comparison, copy), selection: copy?.selection })
        }
        finish(job)
      } catch (cause) {
        finish(job, explain(cause))
      }
    }
    worker.postMessage([source.text, reference.text, limit])
  }

  function expand() {
    if (!result || !nextDifferenceLimit(result) || busy()) return
    const job = start('expanding')
    try {
      calculate(job, result, undefined, result)
    } catch {
      finish(job, unchanged)
    }
  }

  async function compare(copy?: FileRecheck['copy']) {
    if (!ids.length || blocked()) return
    const job = start('picking')
    try {
      const source = fileCompareSource(work, ids)
      const reply = copy?.reference ?? await invoke<unknown>('choose_manuscript_source', { projectId: project.id })
      if (!current(job)) return
      if (reply === null) {
        setMessage(result ? '已取消选择，仍显示上次对照的结果。' : '已取消选择。')
        return finish(job)
      }
      setResult(undefined)
      setKeep(!!copy)
      const reference = copy?.reference ?? checkedSource(reply, 'compare')
      job.stage = 'comparing'
      setPending(job.stage)
      calculate(job, { source, reference }, copy)
    } catch (cause) {
      if (!current(job)) return
      setResult(undefined)
      finish(job, job.stage === 'picking' ? explain(cause) : unavailable)
    }
  }

  function nextReview(comparison: ReviewResult): FileRecheck {
    const { chapterIds } = comparison.source
    if (!keep) return { chapterIds }
    const { index } = comparison.review
    return { chapterIds, copy: {
      reference: comparison.reference, offset: comparison.ranges[index].otherStart,
      kept: reviewChoices(comparison.review), limit: comparison.limit, selection: comparison.selection,
    } }
  }

  function reuse(checked: boolean) {
    if (blocked() || !result) return
    setKeep(checked)
    setMessage('')
    if (!checked && (result.review.kept.size || result.review.unlisted)) {
      const index = result.review.inspecting ?? Math.max(0, result.review.index)
      setResult({ ...result, review: { index, kept: new Map() } })
    }
  }

  function closeDirectory(selection: DirectorySelection, index?: number) {
    if (busy() || !result) return
    let review = result.review
    if (index !== undefined && result.ranges[index]) {
      focusChoice.current = true
      review = openDifference(review, index)
      setMessage('')
    }
    setResult({ ...result, selection, review })
    setDirectory(false)
  }

  async function edit(target: ReaderLocation, button: HTMLButtonElement) {
    if (!result || blocked()) return
    retryEdit.current = button
    const job = start('editing')
    const valid = () => current(job) && !composing.current
    try {
      const ok = await onEdit(target, nextReview(result), valid)
      finish(job, ok ? '' : inactive)
    } catch {
      finish(job, inactive)
    }
  }

  function guardInput(event: MouseEvent) {
    // A second press after closing a nested dialog can hit the chapter
    // selector underneath and discard the entire review. Keep double-click
    // text selection in the excerpts and chapter search field intact.
    // A native number stepper acts on mousedown, before the click.
    if ((composing.current || event.detail > 1) &&
        (event.target as Element).closest('button,input[type=checkbox],input[type=number],label:has(input)')) {
      event.preventDefault()
      event.stopPropagation()
    }
  }
  const disabled = !!pending
  const info = closeNotice || (pending && stages[pending]) || message
  return <><dialog ref={dialog} aria-labelledby={titleId} className="file-compare"
    onCancel={event => { event.preventDefault(); close() }}
    onCompositionStartCapture={() => { composing.current = true }}
    onCompositionEndCapture={() => { composing.current = false }}
    onKeyDownCapture={event => {
      if (event.repeat && (event.key === 'Enter' || event.key === ' ') &&
          (event.target as Element).closest('button,input[type=checkbox]')) event.preventDefault()
    }}
    onPointerDownCapture={guardInput} onMouseDownCapture={guardInput} onClickCapture={guardInput}>
    <header className="compare-head">
      <div><h2 ref={heading} tabIndex={-1} id={titleId}>对照外部稿</h2>
        <p title={work.title}>{work.title}</p></div>
      <button type="button" disabled={disabled} onClick={close}>关闭</button>
    </header>
    <div className="compare-body">
      <fieldset className="compare-selection" disabled={disabled}>
        <ExportSelection chapters={work.chapters} currentId={currentId} ids={ids}
          onChange={change} orderLabel="对照顺序"/>
        <p>按所选顺序拼接正文，不另加章名或换行。</p>
      </fieldset>
      <div className="compare-detail">
        {result ? <>
          <div className="compare-file">
            <Icon name="document" size={19}/>
            <div><bdi title={result.reference.fileName}>{result.reference.fileName}</bdi>
              <small>{result.reused && '上次选稿副本 · '}{result.reference.encoding} · {result.reference.bytes.toLocaleString('zh-CN')} 字节</small></div>
            {result.ranges.length > 0 && <button type="button" aria-haspopup="dialog" disabled={disabled}
              onClick={() => { if (!blocked()) setDirectory(true) }}>差异目录</button>}
            <button type="button" ref={picker} disabled={disabled} onClick={() => void compare()}>重新选择</button>
          </div>
          <FileComparePreview result={result} review={result.review} reuse={keep} work={work}
            expanding={pending === 'expanding' && !directory} onExpand={expand} onStop={stop}
            onChange={review => { setMessage(''); setResult({ ...result, review }) }}
            disabled={disabled} blocked={blocked} onEdit={edit}
            onReview={(edit, mode) => { setError(''); setMessage(''); setProposal({ edit, mode }) }}/>
        </> : <div className="compare-center">
          <Icon name="splitY" size={34}/>
          {pending === 'comparing' ? <>
            <h3>{keep ? '正在与上次选稿副本对照…' : stages.comparing}</h3>
            <button type="button" onClick={stop}>取消对照</button>
          </> : <>
            <h3>{!ids.length ? '请先选择章节' : recheck ? '重新选择对照稿' : '与哪份稿件对照？'}</h3>
            <p>选择 TXT 或 Markdown 文件，文件名可以不同。</p>
            <p>保留标记、空格和换行，忽略文件编码和开头的 BOM。</p>
            <button type="button" ref={picker} disabled={disabled || !ids.length} className="primary" onClick={() => void compare()}>
              <Icon name="folderOpen"/>选择对照稿</button>
            <small>UTF-8 或带 BOM 的 UTF-16<br/>文件与两边的 UTF-8 正文各不超过 8 MiB</small>
          </>}
        </div>}
      </div>
    </div>
    <div className="compare-foot">
      {result && result.ranges.length > 0 && <label>
        <input type="checkbox" disabled={disabled} checked={keep}
          onChange={event => reuse(event.target.checked)}/>继续对照时沿用此稿
      </label>}
      {error ? <p role="alert">{error}</p> : <p role="status">{info || (result?.review.kept.size || result?.review.unlisted
        ? '保留标记仅本次有效。取消勾选会清除标记，正文不变。'
        : result && keep ? '仅用选稿时的内存副本。文件有更新请重新选择。'
        : result?.ranges.length ? '勾选后可逐处保留原文。未勾选时，回正文后需重新选稿。'
        : '外部文件只读。')}</p>}
    </div>
  </dialog>
  {directory && result && <FileCompareDirectory work={work} result={result} review={result.review}
    selection={result.selection} expanding={pending === 'expanding'} onExpand={expand} onStop={stop}
    error={error} onClose={closeDirectory}/>}
  {proposal && result && <AdoptionDialog edit={proposal.edit} work={work} closeNotice={closeNotice}
    fileName={(result.reused ? '上次选稿副本 · ' : '') + (result.reference.fileName ?? '外部稿')} cancel={() => setProposal(undefined)}
    rewrite={proposal.mode === 'rewrite' ? draft => planFileRewrite(result, result.review.index, draft) : undefined}
    confirm={(edit, current) => onAdopt(edit, nextReview(result), () =>
      current() && !!dialog.current?.open && !composing.current && !active.current)}/>}
  </>
}
