import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Icon } from './Icons'
import { MarkedExcerpt, codePoints } from './MarkedText'
import { planFileAdoption } from './fileAdoption'
import type { AdoptionEdit } from './adoptionEdit'
import { fileExcerpt, nextDifferenceLimit, type FileComparison } from './fileCompareModel'
import { keepOriginal, restoreOriginal, reviewList, type FileReview } from './fileCompareReview'
import { fileCompareLocation, filePosition, type FileCompareSource } from './fileCompareSource'
import type { Snapshot } from './manuscriptImport/model'
import type { ReaderLocation } from './readerEdit'
import type { Work } from './native'

export interface ComparisonResult extends FileComparison {
  source: FileCompareSource
  reference: Snapshot
}

function Passage({ side, label, position, excerpt, codes }: {
  side: 'current' | 'other'
  label: string
  position?: { line: number; column: number }
  excerpt: ReturnType<typeof fileExcerpt>
  codes: boolean
}) {
  return <section className={'compare-passage ' + side}>
    <div className="compare-caption">
      <strong>{side === 'current' ? '已保存正文' : '外部稿'}</strong>
      <bdi title={label}>{label}</bdi>
      {position && <small>第 {position.line} 行 · 第 {position.column} 列</small>}
    </div>
    {codes && <code className="compare-codes" tabIndex={0} dir="ltr">
      {excerpt.mark ? codePoints(excerpt.mark)
        : excerpt.shortened ? '超长字符' : '无字符'}{excerpt.shortened && ' …'}
    </code>}
    <MarkedExcerpt context={excerpt} testId={'file-' + side + '-mark'}/>
  </section>
}

function selectedChange(result: ComparisonResult, index: number) {
  const { source, reference, ranges, truncated } = result
  const { start, end, otherStart, otherEnd } = ranges[index]
  const current = fileExcerpt(source.text, start, end)
  const other = fileExcerpt(reference.text, otherStart, otherEnd)
  const position = filePosition(reference.text, otherStart)
  try {
    // A single keystroke must not replace an entire unpreviewed passage.
    const grouped = truncated && index === ranges.length - 1
    const location = fileCompareLocation(source, start, current.shortened || grouped ? start : end)
    const manual = grouped ? '合并段内可能有相同文字，回正文将定位到起点。'
      : current.shortened ? '长段只显示开头，回正文将定位到起点。'
      : location.crossChapter ? '差异跨章，回正文只选中开头的一个字符。'
      : undefined
    const adoption = manual ? undefined : planFileAdoption(result, index)
    const hint = manual ?? adoption?.reason ?? '确认后只改这一处。'
    return { current, other, position, location, hint, plan: adoption?.plan }
  } catch {
    return { current, other, position, hint: '无法安全选中这个位置，请在正文中手动定位。' }
  }
}

export function FileComparePreview({ result, review, reuse, onChange, work, disabled, blocked,
  expanding, onExpand, onStop, onEdit, onReview }: {
  result: ComparisonResult
  review: FileReview
  reuse: boolean
  onChange: (review: FileReview) => void
  work: Work
  disabled: boolean
  blocked: () => boolean
  expanding: boolean
  onExpand: () => void
  onStop: () => void
  onEdit: (target: ReaderLocation, button: HTMLButtonElement) => void
  onReview: (edit: AdoptionEdit, mode: 'adopt' | 'rewrite') => void
}) {
  const [codes, setCodes] = useState(false)
  const root = useRef<HTMLDivElement>(null)
  const focusAfterDecision = useRef(false)
  const cancelExpansion = useRef<HTMLButtonElement>(null)
  const nextLimit = nextDifferenceLimit(result)
  const inspecting = review.inspecting !== undefined
  const index = review.inspecting ?? review.index
  const kept = review.kept.size
  const pending = result.ranges.length - kept
  const visible = reviewList(result, review)
  const position = visible.indexOf(index)
  const progress = position < 0 ? '' : '，当前第 ' + (position + 1) + ' 处'
  // The filter is for navigation only. Adoption and the grouped tail must
  // always use the original unfiltered ranges, including their neighbors.
  function move(by: number) {
    const next = visible[position + by]
    if (next === undefined || blocked()) return
    onChange(inspecting ? { ...review, inspecting: next } : { ...review, index: next })
  }
  function decide(next: FileReview) {
    if (blocked()) return
    focusAfterDecision.current = true
    onChange(next)
  }
  useLayoutEffect(() => {
    if (expanding) {
      focusAfterDecision.current = true
      cancelExpansion.current?.focus({ preventScroll: true })
      return
    }
    if (!focusAfterDecision.current) return
    focusAfterDecision.current = false
    // Do not leave keyboard focus on the same action for an unseen change.
    root.current?.querySelector<HTMLElement>('[data-review-focus]')?.focus({ preventScroll: true })
  }, [review, expanding])
  useLayoutEffect(() => {
    if (!visible.length) return
    const dialog = root.current?.closest('dialog')
    function jump(event: KeyboardEvent) {
      if (event.key !== 'F7' || event.ctrlKey || event.altKey || event.metaKey || !dialog?.open ||
          !(event.target instanceof Node) || (event.target !== document.body && !dialog.contains(event.target))) return
      event.preventDefault()
      event.stopPropagation()
      if (event.isComposing || event.keyCode === 229 || event.repeat) return
      move(event.shiftKey ? -1 : 1)
    }
    document.addEventListener('keydown', jump, true)
    return () => document.removeEventListener('keydown', jump, true)
  })
  const item = useMemo(() => index >= 0 ? selectedChange(result, index) : undefined, [result, index])
  const plan = item?.plan
  const target = item?.location?.target
  const number = target && work.chapters.filter(c => !c.archived).findIndex(c => c.id === target.chapter.id) + 1
  return <div className="compare-result" ref={root} data-testid="file-comparison"
    onKeyDownCapture={event => {
      // Focus moves to a list button when a choice removes the current item.
      if (event.repeat && event.target instanceof HTMLButtonElement &&
          (event.key === 'Enter' || event.key === ' ')) event.preventDefault()
    }}
    data-state={item ? 'different' : kept ? 'reviewed' : 'match'}>
    {(item || kept > 0) && <div className="compare-navigator">
      {kept ? <div className="compare-lists" role="group" aria-label="对照进度" aria-live="polite" aria-atomic="true">
        <button type="button" disabled={disabled} aria-pressed={!inspecting} aria-label="查看待核对"
          aria-description={pending + ' 处待核对' + (inspecting ? '' : progress)} data-review-focus={pending ? '' : undefined}
          onClick={() => { if (inspecting && !blocked()) onChange({ ...review, inspecting: undefined }) }}>
          待核对 {pending && !inspecting ? (position + 1) + ' / ' : ''}{pending}
        </button>
        <button type="button" disabled={disabled} aria-pressed={inspecting} aria-label="查看已保留"
          aria-description={kept + ' 处已保留' + (inspecting ? progress : '')} data-review-focus={!pending ? '' : undefined}
          onClick={() => {
            if (!inspecting && !blocked()) onChange({ ...review, inspecting: result.ranges.findIndex((_, i) => review.kept.has(i)) })
          }}>
          已保留 {inspecting ? (position + 1) + ' / ' : ''}{kept}
        </button>
      </div> : <strong aria-live="polite" aria-atomic="true" tabIndex={-1} data-review-focus>
        差异　{index + 1} / {result.ranges.length}
      </strong>}
      {item && <>
        <button type="button" disabled={disabled} aria-pressed={codes} title="查看标记处的 Unicode 码点"
          onClick={() => setCodes(!codes)}>字符编码</button>
        <button type="button" disabled={disabled || position === 0} onClick={() => move(-1)}
          title="上一处（Shift+F7）" aria-keyshortcuts="Shift+F7">上一处</button>
        <button type="button" disabled={disabled || position + 1 === visible.length} onClick={() => move(1)}
          title="下一处（F7）" aria-keyshortcuts="F7">下一处</button>
      </>}
    </div>}
    {item ? <>
      {result.truncated && !inspecting && <div className="compare-more"
        onMouseDownCapture={event => { if (event.detail > 1) event.preventDefault() }}
        onClickCapture={event => { if (event.detail > 1) event.stopPropagation() }}>
        <small>{!nextLimit ? '已达到展开上限，末段合并了余下的差异。可缩小选章范围。'
          : kept ? '待核对的最后一组合并了多处差异。' : '第 ' + result.ranges.length + ' 处合并了余下的差异。'}</small>
        {expanding ? <button key="stop" ref={cancelExpansion} type="button" onClick={onStop}>取消展开</button>
          : nextLimit && <button key="more" type="button" disabled={disabled} onClick={onExpand}
            title={'最多展开到第 ' + nextLimit + ' 处，保留已核对的位置'}>展开后续</button>}
      </div>}
      <Passage side="current" label={target ? '第 ' + number + ' 章 · ' + target.chapter.title : '所选正文'}
        position={item.location} excerpt={item.current} codes={codes}/>
      <Passage side="other" label={item.other.shortened ? '仅显示差异开头' : '原文'}
        position={item.position} excerpt={item.other} codes={codes}/>
      <div className="compare-action"
        onMouseDownCapture={event => { if (event.detail > 1) event.preventDefault() }}
        onClickCapture={event => { if (event.detail > 1) event.stopPropagation() }}>
        {inspecting ? <>
          <span>已保留原文。想再考虑这处改动，可恢复待核对。</span>
          <button type="button" disabled={disabled}
            onClick={() => decide(restoreOriginal(review))}>恢复待核对</button>
        </> : <>
          <span>{item.hint}</span>
          {plan && reuse && <button type="button" disabled={disabled} title="正文不变，接着查看下一处待核对的差异"
            onClick={() => decide(keepOriginal(result, review, plan))}>保留原文</button>}
          {target && <button type="button" className={plan ? undefined : 'primary'} disabled={disabled}
            onClick={event => onEdit(target, event.currentTarget)}>回正文修改</button>}
          {plan && <button type="button" disabled={disabled} aria-haspopup="dialog" title="用自己的写法替换标记处，预览后再确认"
            onClick={() => { if (!blocked()) onReview(plan, 'rewrite') }}>自行改写</button>}
          {plan && <button type="button" className="primary" disabled={disabled} aria-haspopup="dialog"
            onClick={() => { if (!blocked()) onReview(plan, 'adopt') }}>采纳此处</button>}
        </>}
      </div>
    </> : kept ? <div className="compare-center reviewed" role="status"
      onMouseDown={event => {
        // The last Keep button disappears between the two clicks.
        if (event.detail > 1 && event.target === event.currentTarget) event.preventDefault()
      }}>
      <Icon name="book" size={34}/>
      <h3>已核对全部差异</h3>
      <p>已保留 {kept} 处原文，正文与外部稿仍有差异。</p>
      <p>可在「已保留」中回看，或关闭窗口结束本次对照。</p>
    </div> : <div className="compare-center" role="status">
      <Icon name="checkCircle" size={34}/>
      <h3>正文一致</h3>
      <p>{result.source.chapterIds.length} 章 · {result.source.bytes.toLocaleString('zh-CN')} 字节（UTF-8）</p>
      <p>解码后的文字、空格和换行均相同。</p>
    </div>}
  </div>
}
