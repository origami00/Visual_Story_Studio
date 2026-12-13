import { useEffect, useMemo, useRef, useState } from 'react'
import { relationPath } from './relationPath'
import { relationName, type EventRelation, type StoryEvent } from './types'
import './relationTrace.css'

interface Props {
  event: StoryEvent
  events: Map<string, StoryEvent>
  relations: EventRelation[]
  onOpen: (r: EventRelation, current: () => boolean) => Promise<string>
}

function distinctLabels(entries: [string, string][]): Map<string, string> {
  const counts = new Map<string, number>()
  for (const [, label] of entries) counts.set(label, (counts.get(label) ?? 0) + 1)
  return new Map(entries.map(([id, label]) => [id, counts.get(label)! > 1 ? label + ' · ' + id : label]))
}

export function RelationTrace({event, events, relations, onOpen}: Props) {
  const [other, setOther] = useState('')
  const [reverse, setReverse] = useState(false)
  const [type, setType] = useState('')
  const [guesses, setGuesses] = useState(false)
  const [page, setPage] = useState(0)
  const [checking, setChecking] = useState(false)
  const [notice, setNotice] = useState('')
  const operation = useRef(0)
  useEffect(() => () => { ++operation.current }, [])
  async function openRecord(record: EventRelation) {
    const version = ++operation.current
    const current = () => version === operation.current
    setNotice('')
    setChecking(true)
    try {
      const message = await onOpen(record, current)
      if (current()) setNotice(message)
    } catch {
      if (current()) setNotice('无法核对关系记录，请重试。')
    } finally {
      if (current()) setChecking(false)
    }
  }
  const choices = useMemo(() => distinctLabels(Array.from(events.values(), item => [item.id, item.title])), [events])
  const types = useMemo(() => distinctLabels([...new Set(relations.map(r => r.relationType))].sort()
    .map(key => [key, relationName(key)])), [relations])
  const start = reverse ? other : event.id
  const end = reverse ? event.id : other
  const steps = useMemo(() => relationPath(events, relations, start, end, type, guesses),
    [events, relations, start, end, type, guesses])

  const pageSize = 24
  const lastPage = Math.max(0, Math.ceil((steps?.length ?? 0) / pageSize) - 1)
  const offset = Math.min(page, lastPage) * pageSize
  return <section className="ev-trace" aria-label="关系路径">
    <fieldset className="ev-trace-controls" disabled={checking} aria-label="路径筛选" onChange={() => { setNotice(''); setPage(0) }}>
      <label>追踪方向<select aria-label="追踪方向" value={reverse ? 'to' : 'from'} onChange={e => setReverse(e.target.value === 'to')}>
        <option value="from">从当前事件出发</option><option value="to">到达当前事件</option></select></label>
      <label>{reverse ? '路径起点' : '路径终点'}<select aria-label={reverse ? '路径起点' : '路径终点'} value={other} onChange={e => setOther(e.target.value)}>
        <option value="">选择事件</option>{other && !choices.has(other) && <option value={other} disabled>已不可用 · {other}</option>}{Array.from(choices, ([id, label]) =>
          <option key={id} value={id}>{label}{id === event.id ? '（当前事件）' : ''}</option>)}</select></label>
      <label>路径关系类型<select aria-label="路径关系类型" value={type} onChange={e => setType(e.target.value)}>
        <option value="">全部关系类型</option>{type && !types.has(type) && <option value={type} disabled>{relationName(type)}（无记录）</option>}{Array.from(types, ([key, name]) => <option key={key} value={key}>{name}</option>)}</select></label>
      <label className="ev-trace-check"><input type="checkbox" aria-label="包含推测关系" checked={guesses}
        onChange={e => setGuesses(e.target.checked)}/>包含推测关系</label>
    </fieldset>
    {notice && <p role="alert">{notice}</p>}
    <p role="status">{!other ? '选择另一事件查看有向连接，选择当前事件可查找返回路径。' :
      !steps ? '按当前方向和条件，未找到已登记的关系路径。' :
        (start === end ? '返回当前事件，' : '') + '显示一条最短路径，共 ' + steps.length + ' 步。'}</p>
    {steps && <><p className="ev-hint">各步保留作者登记的关系类型。事件的发生时间可在时间线中核对。</p>
      {lastPage > 0 && <nav className="ev-trace-pages" aria-label="路径分页">
        <button type="button" disabled={checking || offset === 0} onClick={() => setPage(offset / pageSize - 1)}>上一页</button>
        <span>第 {offset + 1}–{Math.min(offset + pageSize, steps.length)} 步</span>
        <button type="button" disabled={checking || offset / pageSize === lastPage}
          onClick={() => setPage(offset / pageSize + 1)}>下一页</button></nav>}
      <ol className="ev-trace-steps" start={offset + 1}>{steps.slice(offset, offset + pageSize).map(step =>
        <li key={step.from} data-path-from={step.from} data-path-to={step.to}>
          <h4>{choices.get(step.from)} <span aria-label="指向">→</span> {choices.get(step.to)}</h4>
          {step.records.map(r => <article key={r.id} data-path-relation-id={r.id}>
            <div><strong>{types.get(r.relationType)}</strong><small>{r.isCanonical ? '确定关系' : '推测关系'}</small>
              <button type="button" className="ev-text-action" disabled={checking} onClick={() => void openRecord(r)}>查看关系记录</button></div>
            {r.description && <p>{r.description}</p>}
            <details><summary>来源标识</summary><code>{r.id}</code></details>
          </article>)}
        </li>)}</ol></>}
  </section>
}
