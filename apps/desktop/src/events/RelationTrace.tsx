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

export function RelationTrace({event, events, relations, onOpen}: Props) {
  const [other, setOther] = useState('')
  const [reverse, setReverse] = useState(false)
  const [type, setType] = useState('')
  const [guesses, setGuesses] = useState(false)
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
  const choices = useMemo(() => {
    const names = new Map<string, number>()
    for (const item of events.values()) names.set(item.title, (names.get(item.title) ?? 0) + 1)
    return new Map(Array.from(events.values(), item =>
      [item.id, names.get(item.title)! > 1 ? item.title + ' · ' + item.id : item.title]))
  }, [events])
  const types = useMemo(() => [...new Set(relations.map(r => r.relationType))].sort(), [relations])
  const start = reverse ? other : event.id
  const end = reverse ? event.id : other
  const steps = useMemo(() => relationPath(events, relations, start, end, type, guesses),
    [events, relations, start, end, type, guesses])

  return <section className="ev-trace" aria-label="关系路径">
    <fieldset className="ev-trace-controls" disabled={checking} aria-label="路径筛选" onChange={() => setNotice('')}>
      <label>追踪方向<select value={reverse ? 'to' : 'from'} onChange={e => setReverse(e.target.value === 'to')}>
        <option value="from">从当前事件出发</option><option value="to">到达当前事件</option></select></label>
      <label>{reverse ? '路径起点' : '路径终点'}<select value={other} onChange={e => setOther(e.target.value)}>
        <option value="">选择事件</option>{other && !choices.has(other) && <option value={other} disabled>已不可用 · {other}</option>}{Array.from(choices, ([id, label]) =>
          <option key={id} value={id}>{label}{id === event.id ? '（当前事件）' : ''}</option>)}</select></label>
      <label>路径关系类型<select value={type} onChange={e => setType(e.target.value)}>
        <option value="">全部关系类型</option>{type && !types.includes(type) && <option value={type} disabled>{relationName(type)}（无记录）</option>}{types.map(key => <option key={key} value={key}>{relationName(key)}</option>)}</select></label>
      <label className="ev-trace-check"><input type="checkbox" checked={guesses}
        onChange={e => setGuesses(e.target.checked)}/>包含推测关系</label>
    </fieldset>
    {notice && <p role="alert">{notice}</p>}
    <p role="status">{!other ? '选择另一事件查看有向连接，选择当前事件可查找返回路径。' :
      !steps ? '按当前方向和条件，未找到已登记的关系路径。' :
        (start === end ? '返回当前事件，' : '') + '显示一条最短路径，共 ' + steps.length + ' 步。'}</p>
    {steps && <><p className="ev-hint">各步保留作者登记的关系类型。事件的发生时间可在时间线中核对。</p>
      <ol className="ev-trace-steps">{steps.map(step =>
        <li key={step.from} data-path-from={step.from} data-path-to={step.to}>
          <h4>{choices.get(step.from)} <span aria-label="指向">→</span> {choices.get(step.to)}</h4>
          {step.records.map(r => <article key={r.id} data-path-relation-id={r.id}>
            <div><strong>{relationName(r.relationType)}</strong><small>{r.isCanonical ? '确定关系' : '推测关系'}</small>
              <button type="button" className="ev-text-action" disabled={checking} onClick={() => void openRecord(r)}>查看关系记录</button></div>
            {r.description && <p>{r.description}</p>}
            <details><summary>来源标识</summary><code>{r.id}</code></details>
          </article>)}
        </li>)}</ol></>}
  </section>
}
