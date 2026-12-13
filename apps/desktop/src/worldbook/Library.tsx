import { useMemo, useState } from 'react'
import { Icon } from '../Icons'
import { loreFields, searchLore, validateLore, worldNames } from './catalog'
import { LoreEditor } from './LoreEditor'
import { LinkPanel } from './LinkPanel'
import { compareLore, worldLabel } from './review'
import { VersionDesk } from './ReviewDesk'
import type { LoreEntity, LoreFields, UsageTarget, WorldbookCommand, WorldbookData } from './types'

type Props = {
  data: WorldbookData
  initialId?: string
  onTrace?: (id:string,versionId?:string)=>void
  initialLinks?: boolean
  guarded: boolean
  disabled: boolean
  readOnly: boolean
  onDirtyChange: (next: boolean) => void
  onSubmit: (change: WorldbookCommand) => void
  onJump?: (target: UsageTarget) => void
  canJump?: (target: UsageTarget) => boolean
}

function Details({ entity }: { entity: LoreEntity }) {
  return <article className="wb-scroll wb-page wb-details" data-entity-kind="loreEntity" data-entity-id={entity.id}>
    <h3>设定描述</h3>
    <p data-search-field="description">{entity.description || '暂无描述'}</p>
    <h3>属性</h3>
    {entity.attributes.length ? <dl>{entity.attributes.map((attribute,i) =>
      <div key={attribute.name}><dt data-search-field={'attributes/'+i+'/name'}>{attribute.name}</dt><dd data-search-field={'attributes/'+i+'/value'}>{attribute.value || '—'}</dd></div>)}</dl>
      : <small>未填写属性</small>}
    <h3>来源</h3>
    {entity.sources.length ? <ol>{entity.sources.map((source,i) => <li data-search-field={'sources/'+i} key={source}>{source}</li>)}</ol>
      : <small>暂无来源记录</small>}
  </article>
}

const tabs = [['detail', '档案'], ['links', '关联与引用'], ['history', '历史版本']] as const
const defaults = { query: '', entityType: '', worldId: undefined, workId: null }
type Filter = Parameters<typeof searchLore>[1]

export function Library({ data, guarded, disabled, readOnly, onDirtyChange, onSubmit, onJump, canJump, onTrace, initialId, initialLinks }: Props) {
  const [filter, setFilter] = useState<Filter>(defaults)
  const [selected, select] = useState(initialId ?? '')
  const [section, setSection] = useState<typeof tabs[number][0]>(initialLinks ? 'links' : 'detail')
  const [draft, setDraft] = useState<{ original?: LoreEntity, fields: LoreFields }>()
  const [problem, setProblem] = useState('')
  const worlds = useMemo(() => worldNames(data), [data])
  const works = useMemo(() => data.targets.filter(t => t.type === 'work'), [data])
  const categories = useMemo(() => Array.from(new Set(data.entities.map(item => item.entityType))), [data])
  const visible = useMemo(() => searchLore(data, filter), [data, filter])
  const item = visible.find(entry => entry.id === selected) ?? (initialId&&selected===initialId?undefined:visible[0])

  function begin(original?: LoreEntity, source?: LoreFields) {
    if (guarded || readOnly || original?.archived) return
    const fields = source ?? original
    setDraft({ original, fields: fields ? loreFields(fields) : {
      name: '', description: '', entityType: filter.entityType, worldId: filter.worldId ?? null,
      attributes: [], sources: [],
    } })
    setProblem('')
    onDirtyChange(true)
  }

  function propose() {
    if (!draft || disabled || readOnly) return
    const { original, fields } = draft
    try {
      validateLore(data, fields)
      if (data.worlds.some(world => world.id === fields.worldId && world.archived))
        throw new Error('归属世界已归档，请重新选择。')
      if (original && !compareLore(data, original, fields).length) {
        setProblem('内容与正式版本相同，请修改后再提交。')
        return
      }
      onSubmit({ kind: 'propose', projectId: data.projectId, snapshot: data.snapshot,
        entityId: original?.id ?? null, baseRevision: original?.revision ?? null, fields: loreFields(fields) })
    } catch (error) {
      setProblem(error instanceof Error ? error.message : '请检查设定内容。')
    }
  }

  function openEntity(id: string) {
    if (guarded) return
    if (!visible.some(entry => entry.id === id)) setFilter(defaults)
    select(id)
    setSection('detail')
  }

  return <div className="wb-split">
    <aside className="wb-index" aria-label="正式设定列表">
      <div className="wb-options">
        <label className="wb-search"><Icon name="search" size={15}/>
          <input type="search" aria-label="检索设定" value={filter.query} disabled={guarded}
            placeholder={filter.workId ? '设定、作品内称谓、属性…' : '检索名称、属性或来源…'}
            onChange={e => setFilter({ ...filter, query: e.target.value })}/>
        </label>
        <select aria-label="按作品筛选" disabled={guarded} value={filter.workId ?? ''}
          onChange={e => setFilter({ ...filter, workId: e.target.value || null })}>
          <option value="">全部作品</option>
          {works.map(w => <option key={w.id} value={w.id}>{w.name}</option>)}
        </select>
        <div>
          <select aria-label="按世界筛选" disabled={guarded}
            value={filter.worldId === undefined ? '' : JSON.stringify(filter.worldId)}
            onChange={e => setFilter({ ...filter, worldId: e.target.value ? JSON.parse(e.target.value) : undefined })}>
            <option value="">全部世界</option><option value="null">项目通用</option>
            {data.worlds.map(w => <option key={w.id} value={JSON.stringify(w.id)}>{w.name}</option>)}
          </select>
          <select aria-label="按分类筛选" value={filter.entityType} disabled={guarded}
            onChange={e => setFilter({ ...filter, entityType: e.target.value })}>
            <option value="">全部分类</option>
            {categories.map(name => <option key={name} value={name}>{name}</option>)}
          </select>
        </div>
      </div>
      <div className="wb-caption">正式设定 · {visible.length}
        {!readOnly && <button type="button" disabled={guarded} onClick={() => begin()}>
          <Icon name="plus" size={14}/>新增设定</button>}
      </div>
      <div className="wb-scroll">
        {visible.map(entry => <button type="button" className="wb-entry" key={entry.id} disabled={guarded}
          aria-pressed={item?.id === entry.id && (!draft || !!draft.original)} onClick={() => openEntity(entry.id)}>
          <strong>{entry.name}</strong><small>{entry.entityType}</small>
          <span>{entry.worldId === null ? '项目通用' : worlds.get(entry.worldId)}</span>
        </button>)}
      </div>
    </aside>
    <div className="wb-content">
      {draft ? <>
        <div className="wb-heading">
          <strong>{draft.original ? '拟定修改 · ' + draft.original.name : '新增设定提案'}</strong>
          <small>确认后才会更新设定库</small>
        </div>
        {problem && <p className="wb-notice" role="alert">{problem}</p>}
        {readOnly && <textarea aria-label="保留的提案" className="wb-backup" readOnly rows={4}
          onFocus={event => event.target.select()}
          value={compareLore(data, null, draft.fields).map(row => row.label + ' · ' + row.after).join('\n\n')}/>}
        <LoreEditor data={data} draft={draft.fields} disabled={disabled || readOnly}
          onChange={fields => { setDraft({ ...draft, fields }); setProblem('') }}
          onSubmit={propose} onCancel={() => { setDraft(undefined); onDirtyChange(false) }}/>
      </> : !item ? <p className="wb-empty">{data.entities.length ? '没有符合筛选条件的设定。' : '暂无正式设定。'}</p> : <>
        <div className="wb-heading" data-entity-kind="loreEntity" data-entity-id={item?.id}>
          <div><small>{worldLabel(data,item.worldId)} · <span data-search-field="category">{item.entityType}</span></small><h2 data-search-field="title">{item.name}</h2></div>
          <span className="wb-confirmed"><Icon name="checkCircle" size={14}/>{item.archived ? '已归档' : '已确认'} · 版本 {item.revision}</span>
          {onTrace && <button type="button" disabled={guarded} onClick={()=>onTrace(item.id)}>追溯此设定</button>}
          {!readOnly && !item.archived && <button type="button" disabled={guarded} onClick={() => begin(item)}>
            <Icon name="pen" size={14}/>拟定修改</button>}
        </div>
        <div className="wb-sections" role="group" aria-label="设定详情">
          {tabs.map(([key, text]) => <button type="button" key={key} aria-pressed={key === section}
            disabled={guarded} onClick={() => setSection(key)}>{text}</button>)}
        </div>
        {section === 'detail' && <Details entity={item}/>}
        {section === 'links' && <LinkPanel key={item.id} data={data} entity={item} readOnly={readOnly || !!item.archived}
          disabled={disabled} onSubmit={onSubmit} onDirtyChange={onDirtyChange}
          onSelect={openEntity} onJump={guarded ? undefined : onJump} canJump={canJump}/>}
        {section === 'history' && <VersionDesk onTrace={onTrace && !guarded ? versionId=>onTrace(item.id,versionId) : undefined} key={item.id} data={data} entity={item}
          onReuse={readOnly || item.archived ? undefined : fields => begin(item, fields)}/>}
      </>}
    </div>
  </div>
}
