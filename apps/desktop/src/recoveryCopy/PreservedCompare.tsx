import { Fragment, lazy, Suspense, useState } from 'react'
import type { Overview, Selection, Source, Version } from './api'
import type { CheckpointNumbers, ComparePair, CompareSide, PreservedComparison } from './compare'

const HistoryCompare = lazy(() => import('../HistoryCompare').then(module => ({ default: module.HistoryCompare })))

interface Props {
  source: Source
  overview: Overview
  selection: Selection
  versions: Version[]
  hasMore: boolean
  result: PreservedComparison | undefined
  busy: boolean
  onClear: () => void
  onCompare: (pair: ComparePair, numbers: CheckpointNumbers) => void
}

const checkpointLabel = (version: Version) => `${version.label} · 检查点 ${version.number}`
const comparedLabel = (side: CompareSide) => side.historyId === null
  ? `保全时的当前稿 · 修订 ${side.number}`
  : `历史检查点 ${side.number}`

export function PreservedCompare({ source, overview, selection, versions, hasMore, result, busy, onClear, onCompare }: Props) {
  const target = selection.state.target
  const checkpoints = versions.filter(version => target.kind !== 'novel' || version.nextUnitId === selection.unitId)
  const [leftId, setLeft] = useState(selection.state.historyId ?? '')
  const [rightId, setRight] = useState('')
  const left = checkpoints.find(version => version.id === leftId)
  const right = checkpoints.find(version => version.id === rightId)
  const canCompare = left && (rightId === '' || (right && left.id !== right.id))

  return <section className="preservation-compare" aria-label="保全正文对照">
    <h3>对照选中段落</h3>
    {checkpoints.length === 0 ? <p>{hasMore ? '加载更早检查点，查找这段正文的历史。' : '这段正文暂无可对照的已保存检查点。'}</p> :
      <div className="preservation-compare-controls">
        <label>左栏检查点
          <select value={leftId} disabled={busy} onChange={event => {
            const id = event.target.value
            onClear()
            setLeft(id)
            if (id === rightId) setRight('')
          }}>
            <option value="">选择历史检查点</option>
            {checkpoints.map(version => <option key={version.id} value={version.id}>{checkpointLabel(version)}</option>)}
          </select>
        </label>
        <label>右栏版本
          <select value={rightId} disabled={busy} onChange={event => {
            onClear()
            setRight(event.target.value)
          }}>
            <option value="">保全时的当前稿</option>
            {checkpoints.filter(version => version.id !== leftId)
              .map(version => <option key={version.id} value={version.id}>{checkpointLabel(version)}</option>)}
          </select>
        </label>
        <button type="button" disabled={busy || !canCompare} onClick={() => {
          if (!left || !canCompare) return
          onCompare({ target, unitId: selection.unitId, leftHistoryId: left.id, rightHistoryId: right?.id ?? null },
            { left: left.number, right: right?.number ?? null })
        }}>核验并对照</button>
      </div>}
    {result && <>
      <details className="preservation-compare-proof">
        <summary>来源与版本证据</summary>
        <dl>
          <dt>保全记录</dt><dd>{source.backupId}</dd>
          <dt>保全清单 SHA-256</dt><dd>{overview.report.manifestSha256}</dd>
          <dt>作品</dt><dd>{target.workId}</dd>
          {target.kind === 'variant' ? <>
            <dt>节点</dt><dd>{target.nodeId}</dd>
            <dt>变体</dt><dd>{target.variantId}</dd>
          </> : <><dt>文稿</dt><dd>{target.documentId}</dd></>}
          <dt>段落标识</dt><dd>{result.unitId}</dd>
          {[result.left, result.right].map((side, index) => <Fragment key={index}>
            <dt>{index === 0 ? '左栏' : '右栏'} · {comparedLabel(side)}</dt>
            {side.historyId !== null && <dd>{side.historyId}</dd>}
            <dd>正文 SHA-256 · {side.sha256}</dd>
          </Fragment>)}
        </dl>
      </details>
      <div className="preservation-compare-body">
        <Suspense fallback={<p role="status">正在加载正文对照…</p>}>
          <HistoryCompare left={result.left.text} right={result.right.text}
            leftLabel={comparedLabel(result.left)} rightLabel={comparedLabel(result.right)} />
        </Suspense>
      </div>
    </>}
  </section>
}
