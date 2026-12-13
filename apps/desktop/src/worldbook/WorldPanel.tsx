import { useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { Icon } from '../Icons'
import { applyEditorChange, editorText } from '../lineEndings'
import type { CalendarView, World, WorldbookData, WorldChange, WorldFields } from './types'
import { checkedWorldRows, parentChoices, saveWorld, worldTypes } from './worlds'
import './worlds.css'

type Props = {
  data: WorldbookData
  disabled: boolean
  readOnly: boolean
  onSubmit: (change: WorldChange) => void
  onDirtyChange: (dirty: boolean) => void
  initialId?: string
  onTrace?: (id:string)=>void
}
type Draft = { id: string | null, fields: WorldFields, base: WorldbookData }

function Calendars({ items, id }: { items: readonly CalendarView[], id: string | null }) {
  const calendars = items.filter(c => c.worldId === null || c.worldId === id)
  return <section className="wbw-calendars" aria-label="历法">
    <h3><Icon name="clock" size={15}/>历法 <small>只读</small></h3>
    {!calendars.length && <small>暂无适用的历法。</small>}
    {calendars.map(item => <article key={item.id}>
      <strong>{item.name}</strong><small>{item.worldId === null ? '项目通用' : '当前世界'}</small>
      <dl>
        <dt>纪元</dt><dd>{item.epoch || '未指定'}</dd>
        <dt>单位</dt><dd>{item.units || '未指定'}</dd>
        <dt>换算</dt><dd>{item.conversion?.trim() ? item.conversion : '未提供换算规则'}</dd>
      </dl>
    </article>)}
  </section>
}

export function WorldPanel({ data, disabled, readOnly, onSubmit, onDirtyChange, onTrace, initialId }: Props) {
  const [selected, select] = useState<string | undefined>(initialId)
  const [draft, setDraft] = useState<Draft>()
  const [error, setError] = useState('')
  const composing = useRef(false)
  // Preserve the original parent labels even if a competing edit removes that branch.
  const source = draft?.base ?? data
  const rows = useMemo(() => checkedWorldRows(source), [source])
  const labels = useMemo(() => new Map(rows.map(({ world }, i) => [world.id, (i + 1) + ' · ' + world.name])), [rows])
  const current = rows.find(r => r.world.id === selected)?.world ?? (initialId&&selected===initialId?undefined:rows[0]?.world)
  const parentOf = draft?.id ?? null
  const parents = useMemo(() => parentChoices(rows, parentOf), [rows, parentOf])
  const locked = disabled || !!draft
  const immutable = readOnly || source.snapshot !== data.snapshot || source.projectId !== data.projectId
  const fields = draft?.fields
  const unchanged = !!(draft?.id && current && fields && fields.name === current.name &&
    fields.description === current.description && fields.worldType === current.worldType &&
    fields.parentWorldId === current.parentWorldId)
  const canSave = !disabled && !immutable && !unchanged && !!fields?.name.trim()

  function begin(world?: World) {
    if (locked || readOnly || world?.archived) return
    const initial: WorldFields = world
      ? { name: world.name, description: world.description, worldType: world.worldType, parentWorldId: world.parentWorldId }
      : { name: '', description: '', worldType: rows.length ? 'custom' : 'main', parentWorldId: null }
    setDraft({ id: world?.id ?? null, fields: initial, base: data })
    onDirtyChange(true)
  }

  function update(change: Partial<WorldFields>) {
    if (!draft || immutable || disabled) return
    setError('')
    setDraft({ ...draft, fields: { ...draft.fields, ...change } })
  }

  function cancel() {
    if (disabled || composing.current) return
    setDraft(undefined)
    setError('')
    onDirtyChange(false)
  }

  function submit() {
    if (!draft || !canSave || composing.current) return
    try {
      onSubmit(saveWorld(data, draft.id, draft.fields))
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : '无法保存当前世界。')
    }
  }

  function shortcut(event: KeyboardEvent) {
    if (event.nativeEvent.isComposing || event.keyCode === 229 || composing.current) {
      event.stopPropagation()
      return
    }
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
      event.preventDefault()
      event.stopPropagation()
      if (!event.repeat) submit()
    }
  }

  if (source.projectId !== data.projectId)
    return <p role="alert">原项目还有未提交的世界档案，请先返回原项目。</p>

  return <section className="wb-worlds" aria-label="世界档案">
    <div className="wbw-workspace">
      <nav aria-label="世界层级">
        <div className="wbw-tools">
          <strong>世界档案</strong><small>{rows.length}</small>
          {!readOnly && <button type="button" disabled={locked} onClick={() => begin()}>
            <Icon name="plus" size={14}/>新建世界
          </button>}
        </div>
        <ol>
          {rows.map(({ world, depth }) => <li key={world.id}>
            <button type="button" onClick={() => select(world.id)} disabled={locked}
              style={{ paddingInlineStart: 10 + Math.min(depth, 6) * 12 }} title={labels.get(world.id)}
              aria-pressed={current?.id === world.id} aria-label={labels.get(world.id)}>
              <Icon name={depth ? 'chevronRight' : 'world'} size={14}/>
              <span>{labels.get(world.id)}</span><small>{world.archived ? '已归档' : worldTypes[world.worldType]}</small>
            </button>
          </li>)}
        </ol>
      </nav>
      {draft && fields ? <div className="wbw-editor"
        onCompositionStart={() => { composing.current = true }}
        onCompositionEnd={() => { composing.current = false }}
        onPointerDownCapture={event => {
          if (composing.current && (event.target as Element).closest('button,select')) event.preventDefault()
        }}
        onKeyDown={shortcut}>
        <div className="wbw-fields">
          <h3>{draft.id ? '编辑世界' : '新建世界'}</h3>
          {immutable && <p role="alert">档案已更新或写入权限已变化。请先复制需要保留的内容。</p>}
          <label>世界名称
            <input autoFocus autoComplete="off" aria-label="世界名称" value={fields.name} readOnly={immutable || disabled}
              onChange={e => update({ name: e.currentTarget.value })}/>
          </label>
          <label>世界类型
            <select aria-label="世界类型" value={fields.worldType} disabled={disabled || immutable}
              onChange={e => update({ worldType: e.currentTarget.value as WorldFields['worldType'] })}>
              {Object.entries(worldTypes).map(([id, label]) => <option value={id} key={id}>{label}</option>)}
            </select>
          </label>
          <label>上级世界
            <select aria-label="上级世界" value={fields.parentWorldId ?? ''} disabled={disabled || immutable}
              onChange={e => update({ parentWorldId: e.currentTarget.value || null })}>
              <option value="">无上级世界</option>
              {parents.map(({ world }) => <option value={world.id} key={world.id} disabled={world.archived}>{labels.get(world.id)}</option>)}
            </select>
          </label>
          <label>世界简介
            <textarea rows={6} aria-label="世界简介" value={editorText(fields.description)} readOnly={immutable || disabled}
              onChange={e => update({ description: applyEditorChange(fields.description, e.currentTarget.value) })}/>
          </label>
          {error && <p role="alert">{error}</p>}
        </div>
        <div className="wbw-actions">
          <button type="button" disabled={disabled} onClick={cancel}>取消</button>
          <button type="button" disabled={!canSave} aria-keyshortcuts="Control+S" onClick={submit}>
            <Icon name="save" size={14}/>{draft.id ? '保存修改' : '创建世界'}
          </button>
        </div>
      </div> : <div className="wbw-detail" data-entity-kind="world" data-entity-id={current?.id}>
        {current ? <>
          <div className="wbw-tools">
            <h2 data-search-field="title">{current.name}</h2>
            {onTrace && <button type="button" disabled={disabled} onClick={()=>onTrace(current.id)}>追溯此世界</button>}
            {!readOnly && !current.archived && <button type="button" disabled={disabled} onClick={() => begin(current)}>
              <Icon name="pencil" size={14}/>编辑世界
            </button>}
          </div>
          <small>{worldTypes[current.worldType]} · 修订 {current.revision}</small>
          {current.parentWorldId && <div className="wbw-parent">上级世界
            <button type="button" disabled={disabled} onClick={() => select(current.parentWorldId ?? undefined)}>
              {labels.get(current.parentWorldId)}
            </button>
          </div>}
          <p data-search-field="description">{current.description || '暂无世界简介。'}</p>
        </> : <p>项目还没有世界档案。</p>}
        <Calendars items={data.calendars} id={current?.id ?? null}/>
      </div>}
    </div>
  </section>
}
