import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Icon } from './Icons'
import { MarkedText, codePoints } from './MarkedText'
import { planFileAdoption, type FileAdoption } from './fileAdoption'
import { fileExcerpt, type FileComparison } from './fileCompareModel'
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
  const body = useRef<HTMLDivElement>(null)
  const mark = useRef<HTMLElement>(null)
  const { before, after, leading, trailing, shortened } = excerpt
  useLayoutEffect(() => {
    const box = body.current!, focus = mark.current!
    // Scroll the snippet only. Long runs of line breaks must not move the dialog.
    function reveal() {
      box.scrollTop = Math.max(0, focus.offsetTop - box.clientHeight / 3)
    }
    reveal()
    const observer = new ResizeObserver(reveal)
    observer.observe(box)
    return () => observer.disconnect()
  }, [excerpt])
  return <section className={'compare-passage ' + side}>
    <div className="compare-caption">
      <strong>{side === 'current' ? '已保存正文' : '外部稿'}</strong>
      <bdi title={label}>{label}</bdi>
      {position && <small>第 {position.line} 行 · 第 {position.column} 列</small>}
    </div>
    {codes && <code className="compare-codes" tabIndex={0} dir="ltr">
      {excerpt.mark ? codePoints(excerpt.mark)
        : shortened ? '超长字符' : '无字符'}{shortened && ' …'}
    </code>}
    <div className="compare-excerpt" ref={body} tabIndex={0}>
      {leading && <span aria-hidden>…</span>}{before}
      <mark ref={mark} data-testid={'file-' + side + '-mark'}
        data-empty={!excerpt.mark ? shortened ? '超长字符' : '此处为空' : undefined}>
        <MarkedText text={excerpt.mark}/>
      </mark>
      {after}{(shortened || trailing) && <span aria-hidden>…</span>}
    </div>
  </section>
}

function selectedChange({ source, reference, ranges, truncated }: ComparisonResult, index: number) {
  const { start, end, otherStart, otherEnd } = ranges[index]
  const current = fileExcerpt(source.text, start, end)
  const other = fileExcerpt(reference.text, otherStart, otherEnd)
  const position = filePosition(reference.text, otherStart)
  try {
    // A single keystroke must not replace an entire unpreviewed passage.
    const grouped = truncated && index === ranges.length - 1
    const location = fileCompareLocation(source, start, current.shortened || grouped ? start : end)
    const hint = grouped ? '合并段内可能有相同文字，回正文将定位到起点。'
      : current.shortened ? '长段只显示开头，回正文将定位到起点。'
      : location.crossChapter ? '差异跨章，回正文只选中开头的一个字符。'
      : start === end ? '正文此处为空，回正文将定位到插入点。'
      : '回正文将选中标记处，请手动修改。'
    return { current, other, position, location, hint }
  } catch {
    return { current, other, position, hint: '无法安全选中这个位置，请在正文中手动定位。' }
  }
}

export function FileComparePreview({ result, work, disabled, blocked, onEdit, onReview }: {
  result: ComparisonResult
  work: Work
  disabled: boolean
  blocked: () => boolean
  onEdit: (target: ReaderLocation, button: HTMLButtonElement) => void
  onReview: (edit: FileAdoption) => void
}) {
  const [index, setIndex] = useState(0)
  const [codes, setCodes] = useState(false)
  const root = useRef<HTMLDivElement>(null)
  const count = result.ranges.length
  useLayoutEffect(() => {
    if (!count) return
    const dialog = root.current?.closest('dialog')
    function jump(event: KeyboardEvent) {
      if (event.key !== 'F7' || event.ctrlKey || event.altKey || event.metaKey || !dialog?.open ||
          !(event.target instanceof Node) || (event.target !== document.body && !dialog.contains(event.target))) return
      event.preventDefault()
      event.stopPropagation()
      if (blocked() || event.isComposing || event.keyCode === 229 || event.repeat) return
      setIndex(at => Math.max(0, Math.min(count - 1, at + (event.shiftKey ? -1 : 1))))
    }
    document.addEventListener('keydown', jump, true)
    return () => document.removeEventListener('keydown', jump, true)
  }, [count, blocked])
  const item = useMemo(() => count ? selectedChange(result, index) : undefined, [result, index, count])
  const adoption = useMemo(() => count ? planFileAdoption(result, index) : undefined, [result, index, count])
  const target = item?.location?.target
  const number = target && work.chapters.filter(c => !c.archived).findIndex(c => c.id === target.chapter.id) + 1
  return <div className="compare-result" ref={root} data-testid="file-comparison" data-state={item ? 'different' : 'match'}>
    {item ? <>
      <div className="compare-navigator">
        <strong aria-live="polite" aria-atomic="true">差异　{index + 1} / {count}</strong>
        <button type="button" disabled={disabled} aria-pressed={codes} title="查看标记处的 Unicode 码点"
          onClick={() => setCodes(!codes)}>字符编码</button>
        <button type="button" disabled={disabled || index === 0} onClick={() => setIndex(index - 1)}
          title="上一处（Shift+F7）" aria-keyshortcuts="Shift+F7">上一处</button>
        <button type="button" disabled={disabled || index + 1 === count} onClick={() => setIndex(index + 1)}
          title="下一处（F7）" aria-keyshortcuts="F7">下一处</button>
      </div>
      {result.truncated && <small>差异较多，第 100 处合并了余下的差异。</small>}
      <Passage side="current" label={target ? '第 ' + number + ' 章 · ' + target.chapter.title : '所选正文'}
        position={item.location} excerpt={item.current} codes={codes}/>
      <Passage side="other" label={item.other.shortened ? '仅显示差异开头' : '原文'}
        position={item.position} excerpt={item.other} codes={codes}/>
      <div className="compare-action">
        <span>{adoption?.plan ? '采纳前可预览，确认后只改这一处。'
          : !target || item.location?.crossChapter || item.current.shortened || result.truncated && index === count - 1
            ? item.hint : adoption?.reason}</span>
        {target && <button type="button" className={adoption?.plan ? undefined : 'primary'} disabled={disabled}
          onClick={event => onEdit(target, event.currentTarget)}>回正文修改</button>}
        {adoption?.plan && <button type="button" className="primary" disabled={disabled} aria-haspopup="dialog"
          onClick={() => { if (!blocked()) onReview(adoption.plan) }}>采纳此处</button>}
      </div>
    </> : <div className="compare-center" role="status">
      <Icon name="checkCircle" size={34}/>
      <h3>正文一致</h3>
      <p>{result.source.chapterIds.length} 章 · {result.source.bytes.toLocaleString('zh-CN')} 字节（UTF-8）</p>
      <p>解码后的文字、空格和换行均相同。</p>
    </div>}
  </div>
}
