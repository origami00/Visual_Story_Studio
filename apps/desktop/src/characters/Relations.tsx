import { useId, useState } from 'react'
import { Icon } from '../Icons'
import { adjacent, otherEnd, type Directory } from './directory'
import type { Intent } from './editorFields'
import type { Character, Relation } from './types'

interface Group {
  person: Character
  caption: string
  incoming: boolean
  outgoing: boolean
  labels: string[]
}

export function connectedPeople(book: Directory, id: string, edges: readonly Relation[]) {
  const grouped = new Map<string, Group>()
  for (const edge of edges) {
    const other = otherEnd(edge, id)
    const group: Group = grouped.get(other) ?? {
      person: book.people.get(other)!, caption: book.captions.get(other)!, incoming: false, outgoing: false, labels: [],
    }
    if (edge.targetCharacterId === id) group.incoming = true
    else group.outgoing = true
    if (!group.labels.includes(edge.relationType)) group.labels.push(edge.relationType)
    grouped.set(other, group)
  }
  return [...grouped.values()]
}

// Each neighbor occupies one of six distinct slots. Keep parallel edges as
// separate history records even when the compact map uses a shared path.
function Network({ focus, people, onPick }: { focus: string; people: Group[]; onPick: (id: string) => void }) {
  const marker = useId().replace(/[^a-zA-Z0-9_-]/g, '')
  const arrow = 'url(#arrow-' + marker + ')'
  const slots = people.map((p, index) => {
    const right = index % 2 === 1
    const count = Math.ceil((people.length - (right ? 1 : 0)) / 2)
    const y = 150 + (Math.floor(index / 2) - (count - 1) / 2) * 94
    return { ...p, right, y }
  })
  return <div className="cast-network-scroll" aria-label="关系网络图">
    <div className="cast-network">
      <svg aria-hidden="true" viewBox="0 0 640 300" preserveAspectRatio="none">
        <defs>
          <marker id={'arrow-' + marker} markerWidth="7" markerHeight="7" refX="6" refY="3" orient="auto-start-reverse">
            <path fill="currentColor" d="M0 0 6 3 0 6Z"/>
          </marker>
        </defs>
        {slots.map(({ person, right, y, incoming, outgoing }) =>
          <path key={person.id} stroke="currentColor" fill="none" strokeWidth={1.6}
            markerStart={incoming ? arrow : undefined} markerEnd={outgoing ? arrow : undefined}
            d={right ? 'M390 150 C433 150 430 ' + y + ' 478 ' + y :
              'M250 150 C207 150 210 ' + y + ' 162 ' + y}/>)}
      </svg>
      <div className="cast-focus" title={focus}>{focus}</div>
      {slots.map(({ person, caption, right, y, labels }) =>
        <button type="button" className={'cast-neighbor ' + (right ? 'cast-east' : 'cast-west')}
          key={person.id} style={{ top: y / 3 + '%' }} title={caption + ' · ' + labels.join('、')}
          onClick={() => onPick(person.id)}>
          <strong>{caption}{person.archived && '（已归档）'}</strong>
          <small>{labels.join('、')}</small>
        </button>)}
    </div>
  </div>
}

export function Relations({ book, person, onPick, onEdit }: {
  book: Directory; person: Character; onPick: (id: string) => void; onEdit?: (intent: Intent) => void
}) {
  const [history, setHistory] = useState(false)
  const [page, setPage] = useState(0)
  const [filter, setFilter] = useState('')
  const query = filter.trim().toLowerCase()
  const all = adjacent(book, person.id, history)
  const filtered = query ? all.filter(edge => {
    const other = book.people.get(otherEnd(edge, person.id))!
    return [edge.relationType, other.name, ...other.aliases].some(s => s.toLowerCase().includes(query))
  }) : all
  const people = connectedPeople(book, person.id, filtered)
  const pages = Math.ceil(people.length / 6)
  const current = Math.max(0, Math.min(page, pages - 1))
  const visible = people.slice(current * 6, current * 6 + 6)
  const visibleIds = new Set(visible.map(slot => slot.person.id))
  const canAdd = book.data.characters.some(ch => ch.id !== person.id && !ch.archived)
  const selectableEvents = book.data.events.filter(event => !event.archived)
  return <div className="cast-section">
    <div className="cast-inline">
      <input placeholder="人物或关系类型" aria-label="筛选关系" value={filter}
        onChange={event => { setFilter(event.target.value); setPage(0) }}/>
      <label><input type="checkbox" checked={history}
        onChange={event => { setHistory(event.target.checked); setPage(0) }}/>显示已结束</label>
      {onEdit && <button type="button" className="cast-primary" disabled={!canAdd}
        title={canAdd ? undefined : '请先添加另一位人物'}
        onClick={() => onEdit({ type: 'addRelation', id: person.id })}><Icon name="plus"/>新增关系</button>}
    </div>
    {!people.length && <p className="cast-muted">{query ? '没有匹配的关系。' :
      history ? '尚未记录人物关系。' : '没有当前关系。可勾选「显示已结束」查看历史。'}</p>}
    {!!people.length && <>
      <Network focus={book.captions.get(person.id)!} people={visible} onPick={onPick}/>
      <div className="cast-inline">
        <small>{people.length} 人 · {filtered.length} 条关系　箭头表示关系方向，同名人物附档案序号</small>
        {pages > 1 && <>
          <button type="button" disabled={!current} onClick={() => setPage(current - 1)}>上一组</button>
          <span>{current + 1} / {pages}</span>
          <button type="button" disabled={current === pages - 1} onClick={() => setPage(current + 1)}>下一组</button>
        </>}
      </div>
      <ul className="cast-rows">
        {filtered.filter(edge => visibleIds.has(otherEnd(edge, person.id))).map(edge => {
          const from = book.people.get(edge.sourceCharacterId)!
          const to = book.people.get(edge.targetCharacterId)!
          const start = edge.validFromEventId && book.events.get(edge.validFromEventId)!.title
          const end = edge.validToEventId && book.events.get(edge.validToEventId)!.title
          const canEnd = selectableEvents.some(event => event.id !== edge.validFromEventId)
          return <li key={edge.id}>
            <div>
              <strong>{book.captions.get(from.id)} → {book.captions.get(to.id)}　{edge.relationType}</strong>
              <small>{start || '未指定起点'} 至 {end || '未指定终点'}{edge.ended ? ' · 已结束' : ''}</small>
              {edge.description && <p>{edge.description}</p>}
            </div>
            {onEdit && !edge.ended && !edge.validToEventId && !from.archived && !to.archived &&
              <button type="button" disabled={!canEnd} title={canEnd ? undefined : '请先登记结束事件'}
                onClick={() => onEdit({ type: 'endRelation', id: person.id, relationId: edge.id })}>结束关系</button>}
          </li>
        })}
      </ul>
    </>}
  </div>
}
