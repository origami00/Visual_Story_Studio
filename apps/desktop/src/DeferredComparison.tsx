import {useEffect, useState} from 'react'
import {PlainComparison, type CompareProps} from './PlainComparison'

type Viewer = typeof import('./HistoryCompare').HistoryCompare
let ready: Viewer | undefined

// The owning history or recovery dialog stays mounted. In particular an
// import failure must leave access to both originals and all dialog guards.
export function DeferredComparison(props: CompareProps) {
  const [Viewer, display] = useState(() => ready)
  const [failed, fail] = useState(false)
  useEffect(() => {
    if (Viewer) return
    let active = true
    void import('./HistoryCompare').then(module => {
      ready = module.HistoryCompare
      if (active) display(() => module.HistoryCompare)
    }, () => {if (active) fail(true)})
    return () => {active = false}
  }, [Viewer])
  if (Viewer) return <Viewer {...props}/>
  return <section className="history-compare hc-loading" aria-label="正文差异对照" aria-busy={!failed}>
    {failed ? <PlainComparison {...props} reason="未能载入差异对照工具。"/> :
      <p role="status">正在打开正文对照…</p>}
  </section>
}
