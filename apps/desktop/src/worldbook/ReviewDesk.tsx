import { useState } from 'react'
import { Icon } from '../Icons'
import { compareLore, reviewProblem, worldLabel, type Decision } from './review'
import type { LoreEntity, LoreFields, WorldbookData } from './types'

function Comparison({ data, from, to, left, right }: {
  data: WorldbookData
  from: LoreFields | null
  to: LoreFields
  left: string
  right: string
}) {
  const changes = compareLore(data, from, to)
  if (!changes.length) return <p className="wb-empty">两个版本的设定内容相同。</p>
  return <div className="wb-changes">
    <div className="wb-diff-head"><b>{left}</b><b>{right}</b></div>
    {changes.map(row => <section key={row.label}>
      <h3>{row.label}</h3>
      <div className="wb-diff"><p>{row.before || '—'}</p><p>{row.after || '—'}</p></div>
    </section>)}
  </div>
}

export function VersionDesk({ data, entity, onReuse, onTrace }: {
  data: WorldbookData, entity: LoreEntity, onTrace?: (versionId:string)=>void, onReuse?: (fields: LoreFields) => void
}) {
  const history = data.history.filter(row => row.entityId === entity.id).sort((a, b) => b.revision - a.revision)
  const [selected, select] = useState('')
  const record = history.find(h => h.id === selected) ?? history[0]
  if (!record) return <p className="wb-empty">尚无历史版本。</p>
  return <div className="wb-scroll wb-page">
    <div className="wb-row">
      <label>对照版本 <select value={record.id} onChange={event => select(event.target.value)}>
        {history.map(h => <option key={h.id} value={h.id}>版本 {h.revision}</option>)}
      </select></label>
      {onTrace && <button type="button" onClick={()=>onTrace(record.id)}>追溯此版本</button>}
      {onReuse && <button type="button" onClick={() => onReuse(record.fields)}><Icon name="copy"/>基于此版本提案</button>}
    </div>
    <p className="wb-reason">{record.reason}</p>
    <Comparison data={data} from={record.fields} to={entity}
      left={'历史版本 ' + record.revision} right={'当前版本 ' + entity.revision}/>
  </div>
}

export function ReviewDesk({ data, disabled, onDecide, initialId, onTrace }: {
  data: WorldbookData, disabled: boolean, onTrace?: (id:string)=>void, onDecide?: (id: string, action: Decision) => void, initialId?: string
}) {
  const [selected, select] = useState(initialId ?? '')
  const [confirm, setConfirm] = useState<Decision>()
  const item = data.proposals.find(p => p.id === selected) ?? data.proposals[0]
  if (!item) return <p className="wb-empty">暂无待处理提案。可在设定库新增设定或拟定修改。</p>
  const source = data.entities.find(e => e.id === item.entityId)
  const pending = item.stage === 'pending'
  const problem = reviewProblem(data, item)
  const next = pending ? 'confirm' : 'requestReview'
  return <div className="wb-split">
    <aside className="wb-index" aria-label="提案列表">
      <div className="wb-caption">待处理 · {data.proposals.length}</div>
      <div className="wb-scroll">
        {data.proposals.map(p => <button type="button" className="wb-entry" key={p.id} disabled={disabled}
          aria-pressed={p.id === item.id} onClick={() => { select(p.id); setConfirm(undefined) }}>
          <strong>{p.fields.name}</strong>
          <small className="wb-flag">{p.stage === 'pending' ? '待确认' : '提案'}</small>
          <span>{p.entityId === null ? '新增' : '修改'} · {worldLabel(data, p.fields.worldId)}</span>
        </button>)}
      </div>
    </aside>
    <section className="wb-content" aria-label="审核设定">
      <div className="wb-heading">
        <div><small>{pending ? '待确认' : '提案'} · {item.fields.entityType}</small>
          <h2>{item.fields.name}</h2></div>
        {onTrace && <button type="button" disabled={disabled} onClick={()=>onTrace(item.id)}>追溯此提案</button>}
        <span>{source ? '基于版本 ' + item.baseRevision : item.entityId ? '原设定不可用' : '新增设定'}</span>
      </div>
      {problem && <p role="alert" className="wb-notice">{problem}</p>}
      <div className="wb-scroll wb-page" key={item.id}>
        <Comparison data={data} from={source ?? null} to={item.fields}
          left={source ? '当前设定 · 版本 ' + source.revision : '当前设定'} right="提案内容"/>
      </div>
      {onDecide && <div className="wb-actions">
        {confirm ? <>
          <span>{confirm === 'reject' ? '将从待处理列表移除此提案。' : '采用后将更新项目内共享的正式设定。'}</span>
          <button type="button" disabled={disabled} onClick={() => setConfirm(undefined)}>取消</button>
          <button type="button" className="wb-primary" disabled={disabled || (!!problem && confirm !== 'reject')}
            onClick={() => onDecide(item.id, confirm)}>{confirm === 'reject' ? '确认退回' : '确认采用'}</button>
        </> : <>
          <button type="button" disabled={disabled} onClick={() => setConfirm('reject')}>退回提案</button>
          <button type="button" disabled={disabled || !!problem} className="wb-primary"
            onClick={() => pending ? setConfirm(next) : onDecide(item.id, next)}>
            <Icon name="check" size={15}/>{pending ? '确认设定' : '提交确认'}
          </button>
        </>}
      </div>}
    </section>
  </div>
}
