import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { ContextView } from './ContextView'
import { CharacterEditor } from './CharacterEditor'
import {
  available, CharacterError, directory, effectiveProfile, localName, locate, searchCharacters,
  traits, workLink, type Directory,
} from './directory'
import type { Editing, Intent } from './editorFields'
import { Relations } from './Relations'
import { profileLabels, referenceLabels, type Character, type CharacterProps } from './types'
import './characters.css'

const tabs = { profile: '档案', works: '作品', network: '关系网', references: '引用', changes: '状态变化' }
type Tab = keyof typeof tabs
type Edit = (intent: Intent) => void

function PersonDetails({ book, person, workId }: { book: Directory; person: Character; workId: string | null }) {
  const link = workLink(book, person.id, workId)
  const profile = effectiveProfile(person, link)
  const populated = traits.filter(field => profile[field])
  return <div className="cast-section">
    {link?.active && <div className="cast-context">
      <strong>《{book.works.get(link.workId)!.title}》　{link.usageRole}</strong>
      <span>项目姓名　{person.name}</span>
      {link.roleDescription && <p data-search-field="workRole">{link.roleDescription}</p>}
    </div>}
    {!!person.aliases.length && <div className="cast-aliases"><small>别名及称谓</small>
      {person.aliases.map((alias,i) => <span data-search-field={'aliases/'+i} key={alias}>{alias}</span>)}</div>}
    {person.description && <p className="cast-summary" data-search-field="description">{person.description}</p>}
    <dl className="cast-traits">
      {populated.map(field => <div key={field}>
        <dt>{profileLabels[field]}{link?.active && Object.hasOwn(link.localProfile, field) && <small>本作</small>}</dt>
        <dd data-search-field={'profile/'+field}>{profile[field]}</dd>
      </div>)}
    </dl>
    {!populated.length && !person.description && !person.aliases.length &&
      <p className="cast-muted">此人物尚未填写详细资料。</p>}
  </div>
}

function Participation({ book, person, onEdit }: { book: Directory; person: Character; onEdit?: Edit }) {
  const links = book.data.links.filter(row => row.characterId === person.id)
  const canJoin = book.data.works.some(work => !work.archived && !workLink(book, person.id, work.id)?.active)
  return <div className="cast-section">
    <div className="cast-inline"><small>每部作品可单独设定称谓和角色功能。</small>
      {onEdit && <button type="button" className="cast-primary" disabled={!canJoin}
        title={canJoin ? undefined : '没有可加入的作品'} onClick={() => onEdit({ type: 'assignWork', id: person.id })}>
        <Icon name="plus"/>加入作品</button>}</div>
    {!links.length && <p className="cast-muted">此人物还没有关联作品。</p>}
    <ul className="cast-rows">{links.map(row => {
      const work = book.works.get(row.workId)!
      return <li key={row.id}>
        <div>
          <strong>《{work.title}》{work.archived && ' · 已归档'}{!row.active && ' · 已退出'}</strong>
          <small>{row.displayName || person.name}　{row.usageRole}</small>
          {row.roleDescription && <p>{row.roleDescription}</p>}
          {traits.filter(field => row.localProfile[field]).map(field =>
            <p key={field}>{profileLabels[field]}　{row.localProfile[field]}</p>)}
        </div>
        {onEdit && !work.archived && <div className="cast-buttons">
          <button type="button" onClick={() => onEdit({ type: 'assignWork', id: person.id, workId: row.workId })}>
            {row.active ? '编辑本作设定' : '恢复出场'}</button>
          {row.active && <button type="button" onClick={() => onEdit({ type: 'leaveWork', id: person.id, linkId: row.id })}>
            退出作品</button>}
        </div>}
      </li>
    })}</ul>
  </div>
}

function References({ book, person, onInspect }: {
  book: Directory; person: Character; onInspect?: CharacterProps['onInspect']
}) {
  const [type, setType] = useState('')
  const records = book.data.references.filter(ref => ref.characterId === person.id)
  const shown = records.filter(ref => !type || ref.type === type)
  return <div className="cast-section">
    <div className="cast-inline">
      <small>项目内的明确引用 · {shown.length} 条</small>
      <select aria-label="引用类型" value={type} onChange={event => setType(event.target.value)}>
        <option value="">全部类型</option>
        {Object.entries(referenceLabels).map(([id, label]) =>
          records.some(ref => ref.type === id) && <option key={id} value={id}>{label}</option>)}
      </select>
    </div>
    <ul className="cast-rows">{shown.map(ref => {
      const enabled = available(book, ref)
      return <li key={ref.id}>
        <div><strong>{ref.label}</strong>
          <small>{referenceLabels[ref.type]} · {ref.workId ? book.works.get(ref.workId)!.title : '项目共享'}
            {!enabled && ' · 暂不可定位'}</small>
          {ref.context && <p>{ref.context}</p>}
        </div>
        {onInspect && <button type="button" disabled={!enabled}
          onClick={() => onInspect(locate(book, person.id, ref.id))}><Icon name="external"/>定位</button>}
      </li>
    })}</ul>
    {!shown.length && <p className="cast-muted">没有匹配的引用记录。</p>}
  </div>
}

function Changes({ book, person }: { book: Directory; person: Character }) {
  const rows = book.data.changes.filter(change => change.characterId === person.id)
  return <div className="cast-section">
    <small>按宿主提供的事件顺序展示，保留每次变化的依据。</small>
    <ol className="cast-rows">{rows.map(row => <li key={row.id}>
      <div>
        <small>{book.events.get(row.eventId)!.title}{row.context && ' · ' + row.context}</small>
        <strong>{row.stateName}　{row.before} → {row.after}</strong>
        {row.description && <p>{row.description}</p>}
      </div>
    </li>)}</ol>
    {!rows.length && <p className="cast-muted">还没有可追溯到事件的状态变化。</p>}
  </div>
}

const pageSize = 60
function DirectoryPane({ book, initialCharacterId, initialWorkId, edit, onInspect,loadContext,onContextTarget }: {
  book: Directory; initialCharacterId?: string; initialWorkId?: string; edit?: Edit
  onInspect?: CharacterProps['onInspect']; loadContext?:CharacterProps['loadContext'];onContextTarget?:CharacterProps['onContextTarget']
}) {
  const [scope, setScope] = useState(initialWorkId || '')
  const [selected, setSelected] = useState(initialCharacterId || '')
  const [query, setQuery] = useState('')
  const [archived, setArchived] = useState(!!book.people.get(initialCharacterId || '')?.archived)
  const [tab, setTab] = useState<Tab>('profile')
  const ledger = useRef<HTMLDivElement>(null)
  const work = book.works.get(scope)
  const workId = work && !work.archived ? work.id : null
  const matches = useMemo(() => searchCharacters(book, query, workId, archived), [book, query, workId, archived])
  const match = matches.findIndex(row => row.id === selected)
  const index = Math.max(match, 0)
  const person = initialCharacterId&&selected===initialCharacterId&&match<0?undefined:matches[index]
  const start = Math.floor(index / pageSize) * pageSize
  const visible = matches.slice(start, start + pageSize)
  const scopeName = (row: Character) => localName(row, workLink(book, row.id, workId))
  const numbers = useMemo(() => new Map(book.data.characters.map((ch, i) => [ch.id, i + 1])), [book])
  const change = person && !person.archived ? edit : undefined
  const activeId = person?.id

  useLayoutEffect(() => {
    const list = ledger.current
    if (!list) return
    list.querySelector('[aria-current="true"]')?.scrollIntoView({ block: 'nearest' })
  }, [activeId, start])
  function pick(id: string) {
    setSelected(id)
    if (!matches.some(ch => ch.id === id)) {
      setScope('')
      setQuery('')
      setArchived(!!book.people.get(id)?.archived)
    }
  }
  function page(offset: number) {
    const target = matches[Math.max(0, start + offset)]
    if (target) setSelected(target.id)
  }

  return <div className="cast-shell">
    <div className="cast-head">
      <h1><Icon name="people" size={18}/>人物档案</h1>
      <select aria-label="作品范围" value={workId || ''} onChange={event => {
        setScope(event.target.value)
        setQuery('')
      }}>
        <option value="">整个项目</option>
        {book.data.works.map(row => !row.archived && <option key={row.id} value={row.id}>{row.title}</option>)}
      </select>
      {edit ? <button type="button" className="cast-primary" onClick={() => edit({ type: 'saveCharacter', id: null })}>
        <Icon name="plus"/>新建人物</button> : <small>只读</small>}
    </div>
    <aside className="cast-sidebar" aria-label="人物目录">
      <label className="cast-search"><Icon name="search" size={14}/>
        <input type="search" aria-label="搜索人物" placeholder="姓名、别名、身份" value={query}
          onChange={event => setQuery(event.target.value)}/></label>
      <div className="cast-inline">
        <small>{matches.length} 人</small>
        <label><input type="checkbox" checked={archived} onChange={event => setArchived(event.target.checked)}/>已归档</label>
      </div>
      <div className="cast-list" ref={ledger} onKeyDown={event => {
        if (event.nativeEvent.isComposing) return
        const position = event.key === 'ArrowDown' ? index + 1 : event.key === 'ArrowUp' ? index - 1 :
          event.key === 'Home' ? 0 : event.key === 'End' ? matches.length - 1 : -1
        if (!matches[position]) return
        event.preventDefault()
        setSelected(matches[position].id)
        requestAnimationFrame(() => ledger.current?.querySelector<HTMLButtonElement>('[aria-current="true"]')?.focus())
      }}>
        {visible.map(ch => <button type="button" aria-current={ch.id === activeId} key={ch.id}
          tabIndex={ch.id === activeId ? 0 : -1} onClick={() => pick(ch.id)} title={scopeName(ch)}>
          <span className="cast-badge" aria-hidden="true">{Array.from(scopeName(ch))[0]}</span>
          <span><strong>{scopeName(ch)}</strong><small>{ch.characterType} · 档案 {numbers.get(ch.id)}</small></span>
        </button>)}
      </div>
      {matches.length > pageSize && <div className="cast-pages">
        <button type="button" disabled={start === 0} onClick={() => page(-pageSize)}>上一页</button>
        <button type="button" disabled={start + pageSize >= matches.length} onClick={() => page(pageSize)}>下一页</button>
      </div>}
      {person && <select className="cast-compact" aria-label="选择人物" value={person.id}
        onChange={event => pick(event.target.value)}>
        {visible.map(ch => <option key={ch.id} value={ch.id}>{scopeName(ch)} · 档案 {numbers.get(ch.id)}</option>)}
      </select>}
    </aside>
    {person ? <div className="cast-main" data-entity-kind="character" data-entity-id={person.id} data-entity-occurrence={workLink(book,person.id,workId)?.id??''}>
      <div className="cast-person">
        <div><h2 data-search-field={workId?'workDisplayName':'title'}>{scopeName(person)}</h2>
          <small><span data-search-field="category">{person.characterType}</span>　档案 {numbers.get(person.id)} · 修订 {person.revision}{archived && ' · 已归档'}</small></div>
        {change && <button type="button" onClick={() => change({ type: 'saveCharacter', id: person.id })}>
          <Icon name="pen" size={14}/>编辑项目档案</button>}
      </div>
      <div role="group" aria-label="人物资料页" className="cast-tabs">
        {(Object.keys(tabs) as Tab[]).map(key => <button type="button" key={key} aria-pressed={tab === key}
          onClick={() => setTab(key)}>{tabs[key]}</button>)}
      </div>
      <div className="cast-content" key={JSON.stringify([activeId, tab])}>
        {tab === 'profile' && <PersonDetails book={book} person={person} workId={workId}/>}
        {tab === 'works' && <Participation book={book} person={person} onEdit={change}/>}
        {tab === 'network' && <Relations book={book} person={person} onPick={pick} onEdit={change}/>}
        {tab === 'references' && <References book={book} person={person} onInspect={onInspect}/>}
        {tab === 'changes' && (loadContext?
          <ContextView person={person} works={book.data.works} captions={book.captions} initialWorkId={workId} snapshot={book.data.snapshot}
            load={loadContext} edit={change} onTarget={onContextTarget}/>:<Changes book={book} person={person}/>)}
      </div>
    </div> : <div className="cast-empty">
      <Icon name="people" size={32}/>
      <h2>{query ? '未找到匹配的人物' : archived ? '暂无归档人物' : workId ? '本作尚未关联人物' : '还没有人物档案'}</h2>
      {workId && <button type="button" onClick={() => { setScope(''); setQuery('') }}>查看整个项目</button>}
    </div>}
  </div>
}

export function CharacterWorkspace({ data, initialCharacterId, initialWorkId, onCommit, onInspect, onProtectedChange, loadContext, onContextTarget }: CharacterProps) {
  const validated = useMemo(() => {
    try { return directory(data) }
    catch (error) { return error instanceof CharacterError ? error.message : '人物资料不可用。' }
  }, [data])
  const [editing, setEditing] = useState<Editing>()
  const [created, setCreated] = useState<{ projectId: string; id: string; count: number }>()
  const latest = typeof validated === 'string' ? undefined : validated
  const book = editing?.base ?? latest
  const protectedDraft = !!editing
  const callback = useRef(onProtectedChange)
  useLayoutEffect(() => { callback.current = onProtectedChange }, [onProtectedChange])
  useLayoutEffect(() => { callback.current?.(protectedDraft) }, [protectedDraft, !!onProtectedChange])
  useEffect(() => {
    if (!protectedDraft) return
    function guard(event: BeforeUnloadEvent) { event.preventDefault(); event.returnValue = true }
    window.addEventListener('beforeunload', guard)
    return () => window.removeEventListener('beforeunload', guard)
  }, [protectedDraft])
  if (!book) return <div className="cast-error" role="alert">{typeof validated === 'string' && validated}</div>
  const added = created?.projectId === book.data.projectId ? created : undefined
  return <section className="cast-workspace" aria-label="人物工作区" onKeyDown={event => event.stopPropagation()}>
    <DirectoryPane key={JSON.stringify([book.data.projectId, added?.count])} book={book}
      initialCharacterId={added?.id || initialCharacterId} initialWorkId={added ? undefined : initialWorkId}
      edit={onCommit ? intent => { if (!editing) setEditing({ base: book, intent }) } : undefined}
      onInspect={onInspect} loadContext={loadContext} onContextTarget={onContextTarget}/>
    {editing && <CharacterEditor editing={editing} latest={latest} commit={onCommit}
      onCancel={() => setEditing(undefined)} onSaved={id => {
        if (editing.intent.type === 'saveCharacter' && editing.intent.id === null)
          setCreated({ id, projectId: editing.base.data.projectId, count: (created?.count ?? 0) + 1 })
        setEditing(undefined)
      }}/>}
  </section>
}
