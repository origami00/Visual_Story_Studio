import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { kindLabels, type Elements } from './model'
import { boundaryFinder, proofPages, proofRuns, type ProofRun, type RunMeasure } from './proof'
import './proof.css'

interface ProofProps {
  lines: Elements
  title: string
  mode: 'read' | 'print'
  onJump: (key: string) => void
}
interface RunProps {
  runs: readonly ProofRun[]
  onJump: ProofProps['onJump']
}

function endsBlank(run: ProofRun) {
  return !run.more && /[\r\n]$/.test(run.text)
}

function Passage({ runs, onJump }: RunProps) {
  return runs.map((run, index) => (
    <button key={index} type="button" className="sp-proof-line" data-kind={run.kind}
      data-proof-key={run.key} data-gap={run.gap} data-blank-end={endsBlank(run)}
      title="回到此段编辑" aria-label={run.text.trim() ? undefined : '编辑空白' + kindLabels[run.kind]}
      onClick={event => {
        const selection = event.currentTarget.ownerDocument.getSelection()
        if (event.detail && selection?.containsNode(event.currentTarget, true) && !selection.isCollapsed) return
        onJump(run.key)
      }}>{run.text}</button>
  ))
}

// Measure actual Chromium line boxes at the same physical width and font as
// the printed page. A hidden, unscaled column avoids guessing CJK/Latin widths.
function measureColumn(meter: HTMLDivElement, runs: readonly ProofRun[]) {
  const doc = meter.ownerDocument
  const nodes = runs.map(run => {
    const node = doc.createElement('div')
    node.className = 'sp-proof-line'
    node.dataset.kind = run.kind
    node.dataset.blankEnd = String(endsBlank(run))
    node.textContent = run.text
    return node
  })
  const fragment = doc.createDocumentFragment()
  for (const node of nodes) fragment.appendChild(node)
  meter.replaceChildren(fragment)
  try {
    const lineHeight = parseFloat(getComputedStyle(meter).lineHeight)
    const range = doc.createRange()
    const metrics = nodes.map((node, index): RunMeasure => {
      const rows = Math.max(1, Math.round(node.offsetHeight / lineHeight))
      const boundary = boundaryFinder(runs[index].text)
      return {
        rows,
        offsetAt(row) {
          const edge = node.getBoundingClientRect().top + row * lineHeight
          const text = node.firstChild!
          return boundary((start, end) => {
            range.setStart(text, start)
            range.setEnd(text, end)
            const rect = range.getClientRects()[0]
            return !rect || rect.top + rect.height / 2 < edge
          })
        },
      }
    })
    return proofPages(runs, metrics)
  } finally {
    meter.replaceChildren()
  }
}

function Paper({ runs, title, onJump }: RunProps & { title: string }) {
  const meter = useRef<HTMLDivElement>(null)
  const [pages, setPages] = useState<ProofRun[][]>([])
  useLayoutEffect(() => {
    const column = meter.current!
    const viewport = column.parentElement!
    let pending = true
    const measure = () => {
      pending = !column.offsetWidth
      if (!pending) setPages(measureColumn(column, runs))
    }
    const fit = () => {
      if (!column.offsetWidth) return
      const scale = (viewport.clientWidth - 24) / column.offsetWidth
      viewport.style.setProperty('--sp-proof-scale', String(Math.max(.1, Math.min(scale, 1))))
      if (pending) measure()
    }
    const observer = new ResizeObserver(fit)
    observer.observe(viewport)
    const fonts = column.ownerDocument.fonts
    fonts.addEventListener('loadingdone', measure)
    fit()
    return () => {
      observer.disconnect()
      fonts.removeEventListener('loadingdone', measure)
    }
  }, [runs])

  return <>
    <div className="sp-proof-meter" ref={meter} aria-hidden="true" />
    <div className="sp-proof-pages">
      {pages.map((page, index) => (
        <article key={index} className="sp-proof-sheet" aria-label={'第 ' + (index + 1) + ' 页'}>
          <div className="sp-proof-running">
            <span title={title}>{title}</span><span>{index + 1} / {pages.length}</span>
          </div>
          <Passage runs={page} onJump={onJump} />
        </article>
      ))}
    </div>
  </>
}

export function ScriptProof({ lines, title, mode, onJump }: ProofProps) {
  const runs = useMemo(() => proofRuns(lines), [lines])
  const name = title.trim() || '未命名剧本'
  return (
    <section key={mode} className="sp-proof-root" data-mode={mode} tabIndex={0}
      aria-label={mode === 'read' ? '剧本阅读' : '剧本 A4 打印预览'}>
      {mode === 'read'
        ? <article className="sp-proof-reader">
            <h2>{name}</h2>
            <Passage runs={runs} onJump={onJump} />
          </article>
        : <Paper runs={runs} title={name} onJump={onJump} />}
    </section>
  )
}
