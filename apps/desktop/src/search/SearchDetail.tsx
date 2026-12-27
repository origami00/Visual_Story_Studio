import { useLayoutEffect, useRef } from 'react'
import { Icon } from '../Icons'
import { fieldLabel } from './fieldLabel'
import { MediaIdentity, mediaTitle } from './MediaIdentity'
import type { SearchCatalog, SearchHit, SearchResolution } from './native'
import type { SearchNavigationTarget as Target } from './navigation'
import { WorkRelationRecord } from './WorkRelationRecord'

interface Props {
  detail: SearchResolution
  catalog: SearchCatalog
  opening: boolean
  resolve: () => Promise<SearchResolution>
  follow: (id: string) => Promise<Target>
  go: (load: () => Promise<Target>) => void
  back: () => void
  focusAction: boolean
}

export function Snippet({ hit }: { hit: SearchHit }) {
  return <span className="search-snippet">{hit.before}<mark>{hit.matched}</mark>{hit.after}</span>
}

export function SearchDetail({ detail, catalog, opening, resolve, follow, go, back, focusAction }: Props) {
  const { hit, references, referencesLimited } = detail
  const action = useRef<HTMLButtonElement>(null)
  useLayoutEffect(() => {
    if (focusAction) action.current?.focus({ preventScroll: true })
  }, [hit.id, focusAction])
  return <aside aria-label="命中上下文与引用" className="search-detail">
    <div className="search-detail-actions">
      <button type="button" className="search-primary" ref={action} disabled={opening}
        onClick={() => go(async () => (await resolve()).hit.target)}>
        {hit.evidence ? '打开关系目标' : '打开准确命中'}<Icon name="chevronRight" size={14}/>
      </button>
      <button type="button" disabled={opening} onClick={back}><Icon name="chevronLeft" size={14}/>返回结果</button>
    </div>
    <div className="search-detail-body">
      <h3>{mediaTitle(hit.target, hit.title)}</h3>
      <MediaIdentity target={hit.target}/>
      <p className="search-basis">依据：{fieldLabel(hit.field)}</p>
      <Snippet hit={hit}/>
      {hit.evidence && <div className="search-evidence" aria-label="匹配路径">
        <h4>匹配依据与路径</h4>
        <p>原始命中：{hit.evidence.seed.title} · {fieldLabel(hit.evidence.seed.field)}</p>
        <Snippet hit={hit.evidence.seed}/>
        <button type="button" disabled={opening} onClick={() => go(async () => {
          const value = await resolve()
          if (!value.hit.evidence) throw new Error('原始命中已不可用。')
          return value.hit.evidence.seed.target
        })}>打开原始命中</button>
        <ol>{hit.evidence.steps.map((step, i) => <li key={step.id}>
          <p>{step.relation} → {mediaTitle(step.target, step.title)}</p>
          <MediaIdentity target={step.target}/>
          {step.context && <p>{step.context}</p>}
          {step.workRelation && <WorkRelationRecord evidence={step.workRelation} works={catalog.works}/>}
          <button type="button" disabled={opening} onClick={() => go(async () => {
            const value = await resolve()
            const current = value.hit.evidence?.steps[i]
            if (!current || current.id !== step.id) throw new Error('关系目标已不可用。')
            return current.target
          })}>打开第 {i + 1} 步目标</button>
        </li>)}</ol>
      </div>}
      <h4>稳定引用与关系</h4>
      {references.length === 0 && <p>未记录可用引用。</p>}
      {referencesLimited && <p>部分引用未能读取，或已达 100 项上限。</p>}
      <ul>{references.map(ref => <li key={ref.id}>
        <button type="button" disabled={opening} onClick={() => go(() => follow(ref.id))}>
          <Icon name="link" size={14}/>{ref.relation} · {mediaTitle(ref.target, ref.title)}
        </button>
        <MediaIdentity target={ref.target}/>
        {ref.context && <p>{ref.context}</p>}
        {ref.workRelation && <WorkRelationRecord evidence={ref.workRelation} works={catalog.works}/>}
      </li>)}</ul>
    </div>
  </aside>
}
