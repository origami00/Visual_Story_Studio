import { useMemo, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { indexLinks, linkCommand, targetKey, targetNames, type LinkDraft } from './links'
import type { LinkChange, LoreEntity, UsageTarget, WorldbookData } from './types'
import './links.css'

interface Props {
  data: WorldbookData
  entity: LoreEntity
  disabled: boolean
  readOnly: boolean
  onSubmit: (change: LinkChange) => void
  onDirtyChange: (dirty: boolean) => void
  onSelect: (entityId: string) => void
  onJump?: (target: UsageTarget) => void
  canJump?: (target: UsageTarget) => boolean
}

function uniqueLabels<T extends { id: string }>(rows: readonly T[], key: (row: T) => string, describe: (row: T) => string) {
  const labels = new Map<string, string>()
  const counts = new Map<string, number>()
  for (const row of rows) {
    const label = describe(row)
    labels.set(key(row), label)
    counts.set(label, (counts.get(label) ?? 0) + 1)
  }
  // Append a stable identity only where the full human-readable labels collide.
  for (const row of rows) {
    const id = key(row)
    const label = labels.get(id)!
    if (counts.get(label)! > 1) labels.set(id, label + ' · ' + row.id)
  }
  return labels
}

function labelsFor(data: WorldbookData) {
  const { targets, worlds } = indexLinks(data)
  const world = (id: string | null) => id === null ? '项目通用' : worlds.get(id)!.name
  const names = uniqueLabels(data.entities, item => item.id,
    item => [item.name, item.entityType, world(item.worldId)].join(' · '))
  const contexts = uniqueLabels(data.targets, row => targetKey(row.type, row.id), row => {
    const work = row.type !== 'work' && row.workId !== null && targets.get(targetKey('work', row.workId))
    return [targetNames[row.type], work && work.name, row.name, row.worldId && world(row.worldId)]
      .filter(Boolean).join(' · ')
  })
  return { names, contexts, targets }
}

export function LinkPanel({ data, entity, disabled, readOnly, onSelect, onSubmit, onDirtyChange, onJump, canJump }: Props) {
  const { names, contexts, targets } = useMemo(() => labelsFor(data), [data])
  const activeTargets = [...targets.values()].filter(target => !target.archived)
  const activeEntities = data.entities.filter(item => !item.archived && item.id !== entity.id)
  const [draft, setDraft] = useState<LinkDraft>()
  const [startedAt, setStartedAt] = useState('')
  const subject = JSON.stringify([data.projectId, data.snapshot, entity.id, entity.revision])
  const [error, setError] = useState('')
  const composing = useRef(false)
  const stale = !!draft && startedAt !== subject
  const locked = readOnly || disabled || stale
  const relations = data.relations.filter(r => r.sourceEntityId === entity.id || r.targetEntityId === entity.id)
  const usages = data.usages.filter(u => u.loreEntityId === entity.id)

  function edit(next?: LinkDraft) {
    if (composing.current || disabled || (next && locked)) return
    setStartedAt(next ? subject : '')
    setDraft(next)
    setError('')
    onDirtyChange(!!next)
  }

  function save() {
    if (!draft || locked || composing.current) return
    let change: LinkChange
    try {
      change = linkCommand(data, entity.id, draft)
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : '请检查关联。')
      return
    }
    setError('')
    onSubmit(change)
  }

  function endpoint(id: string) {
    if (id === entity.id) return <strong>{names.get(id)}</strong>
    return <button type="button" disabled={!!draft || disabled} onClick={() => onSelect(id)}
      title="查看设定">{names.get(id)}</button>
  }

  if (stale) return <section className="wb-links" aria-label="关系与引用">
    <p role="alert">设定或项目版本已更改，不能将原稿提交到这里。</p>
    <div className="wbl-head">
      <button type="button" disabled={disabled} onClick={() => edit()}>放弃编辑</button>
    </div>
  </section>

  return <section className="wb-links" aria-label="关系与引用">
    <div className="wbl-head">
      <strong>{names.get(entity.id)}</strong>
      {!readOnly && !draft && <>
        <button type="button" disabled={disabled || !activeEntities.length} onClick={() => edit({
          kind: 'relate', targetEntityId: '', relationType: '', description: '',
        })}><Icon name="graph" size={14}/>添加关系</button>
        <button type="button" disabled={disabled || !activeTargets.length} onClick={() => edit({
          kind: 'use', targetType: 'work', targetId: '', usageRole: '', alias: '', contextNote: '',
        })}><Icon name="link" size={14}/>添加引用</button>
      </>}
    </div>
    {draft && <div className="wbl-edit" role="group" aria-label={draft.kind === 'relate' ? '添加关系' : '添加引用'}
      onCompositionStart={() => { composing.current = true }}
      onCompositionEnd={() => { composing.current = false }}
      onKeyDown={event => {
        event.stopPropagation()
        if (event.nativeEvent.isComposing || event.keyCode === 229 || composing.current) return
        if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
          event.preventDefault()
          if (!event.repeat) save()
        }
      }}>
      {draft.kind === 'relate' ? <>
        <label>目标设定<select aria-label="目标设定" value={draft.targetEntityId} disabled={locked} autoFocus
          onChange={e => setDraft({ ...draft, targetEntityId: e.currentTarget.value })}>
          <option value="">选择另一条设定…</option>
          {activeEntities.map(item => <option key={item.id} value={item.id}>{names.get(item.id)}</option>)}
        </select></label>
        <label>关系类型<input value={draft.relationType} readOnly={locked} placeholder="如 隶属于"
          onChange={e => setDraft({ ...draft, relationType: e.currentTarget.value })}/></label>
        <label>关系说明<textarea value={draft.description} readOnly={locked} rows={2}
          onChange={e => setDraft({ ...draft, description: e.currentTarget.value })}/></label>
      </> : <>
        <label>引用目标<select aria-label="引用目标" value={draft.targetId ? targetKey(draft.targetType, draft.targetId) : ''}
          disabled={locked} autoFocus onChange={e => {
            const target = targets.get(e.currentTarget.value)
            setDraft({ ...draft, targetType: target?.type ?? 'work', targetId: target?.id ?? '' })
          }}>
          <option value="">从当前项目中选择…</option>
          {activeTargets.map(item => {
            const key = targetKey(item.type, item.id)
            return <option key={key} value={key}>{contexts.get(key)}</option>
          })}
        </select></label>
        <label>使用角色<input value={draft.usageRole} readOnly={locked} placeholder="如 故事背景"
          onChange={e => setDraft({ ...draft, usageRole: e.currentTarget.value })}/></label>
        <label>本次引用称谓<input aria-label="作品内称谓" value={draft.alias} readOnly={locked} placeholder="可选，仅用于本次引用"
          onChange={e => setDraft({ ...draft, alias: e.currentTarget.value })}/></label>
        <label>引用说明<textarea value={draft.contextNote} readOnly={locked} rows={2}
          onChange={e => setDraft({ ...draft, contextNote: e.currentTarget.value })}/></label>
      </>}
      {error && <p role="alert">{error}</p>}
      <div className="wbl-controls">
        <button type="button" disabled={disabled} onClick={() => edit()}>放弃编辑</button>
        <button type="button" disabled={locked} onClick={save} aria-keyshortcuts="Control+Enter">
          {draft.kind === 'relate' ? '保存关系' : '保存引用'}
        </button>
      </div>
    </div>}

    <h3>设定关系 <small>{relations.length}</small></h3>
    {!relations.length && <p>暂无关系</p>}
    {relations.map(r => <article key={r.id}>
      <div className="wbl-edge">
        {endpoint(r.sourceEntityId)}
        <span>{r.relationType}<Icon name="arrow" size={14}/></span>
        {endpoint(r.targetEntityId)}
      </div>
      {r.description && <p>{r.description}</p>}
    </article>)}

    <h3>作品与引用 <small>{usages.length}</small></h3>
    {!usages.length && <p>暂无引用</p>}
    {usages.map(use => {
      const key = targetKey(use.targetType, use.targetId)
      const target = targets.get(key)!
      return <article key={use.id}>
        <div className="wbl-edge">
          {onJump && !target.archived && (!canJump || canJump(target)) ? <button type="button" disabled={disabled || !!draft} onClick={() => onJump(target)}>
            <Icon name="focus" size={14}/>{contexts.get(key)}
          </button> : <strong>{contexts.get(key)}</strong>}
          <span>{use.usageRole}</span>
          {use.alias && <small>{target.workId ? '作品内称谓' : '本次引用称谓'} · {use.alias}</small>}
        </div>
        {use.contextNote && <p>{use.contextNote}</p>}
      </article>
    })}
  </section>
}
