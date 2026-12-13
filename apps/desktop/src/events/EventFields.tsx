import { useState } from 'react'
import { Icon } from '../Icons'
import { relationName } from './EventNetwork'
import { usageRoles, type EventAction, type EventGraph, type EventWorkspaceProps } from './types'

export type EditAction = Extract<EventAction, {kind: 'putEvent' | 'putWorkLink' | 'putRelation'}>

export function currentRecord(action: EditAction, graph: EventGraph): EditAction | undefined {
  switch (action.kind) {
    case 'putEvent': {
      const event = graph.events.find(e => e.id === action.event.id)
      return event && {kind: 'putEvent', event}
    }
    case 'putRelation': {
      const relation = graph.relations.find(r => r.id === action.relation.id)
      return relation && {kind: 'putRelation', relation}
    }
    case 'putWorkLink': {
      const link = graph.workLinks.find(l => l.eventId === action.link.eventId && l.workId === action.link.workId)
      return link && {kind: 'putWorkLink', link}
    }
  }
}

const count = (s: string) => Array.from(s).length

export function validate(action: EditAction) {
  switch (action.kind) {
    case 'putEvent': {
      const e = action.event
      if (!e.title.trim() || count(e.title) > 150) return '请填写 1 至 150 字的事件名称。'
      if (!e.eventCategory.trim() || count(e.eventCategory) > 64) return '请填写 1 至 64 字的事件类别。'
      if (count(e.description) > 20000) return '事实描述最多 20000 字。'
      if (e.narrativeFunctions.length > 32 || e.narrativeFunctions.some(f => !f.trim() || count(f) > 64))
        return '最多 32 项叙事功能，每项 1 至 64 字。'
      break
    }
    case 'putRelation': {
      const r = action.relation
      if (!r.targetEventId || !r.sourceEventId || r.sourceEventId === r.targetEventId) return '请选择两个不同的事件。'
      if (!r.relationType.trim() || count(r.relationType) > 64) return '关系类型须为 1 至 64 字。'
      if (count(r.description) > 20000) return '关系说明最多 20000 字。'
      break
    }
    case 'putWorkLink':
      if (!action.link.workId) return '请选择作品。'
      if (count(action.link.adaptationNote) > 20000) return '作品使用说明最多 20000 字。'
  }
  return ''
}

interface FieldsProps {
  draft: EditAction
  setDraft: (action: EditAction) => void
  graph: EventGraph
  works: EventWorkspaceProps['works']
  existing: boolean
  addition: string
  onAddition: (value: string) => void
}

export function addFunction(action: EditAction, value: string): EditAction {
  const item = value.trim()
  if (action.kind !== 'putEvent' || !item || action.event.narrativeFunctions.includes(item)) return action
  return {...action, event: {...action.event, narrativeFunctions: [...action.event.narrativeFunctions, item]}}
}

export function EventFields({draft, setDraft, graph, works, existing, addition, onAddition}: FieldsProps) {
  const relationTypes = ['causes','enables','prevents','motivates','reveals']
  const [customType, setCustomType] = useState(draft.kind === 'putRelation' && !relationTypes.includes(draft.relation.relationType))
  if (draft.kind === 'putEvent') {
    const e = draft.event
    const patch = (fields: Partial<typeof e>) => setDraft({...draft, event: {...e, ...fields}})
    const append = () => { setDraft(addFunction(draft, addition)); onAddition('') }
    return <>
      <label>事件名称<input autoFocus value={e.title} onChange={v => patch({title: v.target.value})}/></label>
      <label>事实描述<textarea aria-label="事实描述" rows={4} value={e.description} onChange={v => patch({description: v.target.value})}/></label>
      <div className="ev-field-pair">
        <label>事件类别<input aria-label="事件类别" value={e.eventCategory} list="ev-categories" onChange={v => patch({eventCategory: v.target.value})}/>
          <datalist id="ev-categories">{['行动','发现','冲突','变化','其他'].map(c => <option key={c}>{c}</option>)}</datalist></label>
        <label>重要性<select aria-label="重要性" value={e.importance} onChange={v => patch({importance: Number(v.target.value)})}>
          {[1,2,3,4,5].map(n => <option key={n} value={n}>{n} / 5</option>)}</select></label>
      </div>
      <div className="ev-functions"><label>叙事功能<input value={addition} placeholder="输入功能后按回车，可添加多项"
        onChange={v => onAddition(v.target.value)} onKeyDown={v => {
          if (v.key === 'Enter' && !v.nativeEvent.isComposing) { v.preventDefault(); append() }
        }}/></label><button type="button" aria-label="添加叙事功能" disabled={!addition.trim()} onClick={append}>
          <Icon name="plus"/></button></div>
      {e.narrativeFunctions.length > 0 && <div className="ev-chips">{e.narrativeFunctions.map(f =>
        <button type="button" key={f} aria-label={'移除叙事功能 · ' + f}
          onClick={() => patch({narrativeFunctions: e.narrativeFunctions.filter(x => x !== f)})}>{f}<Icon name="close" size={12}/></button>)}</div>}
    </>
  }
  if (draft.kind === 'putWorkLink') {
    const l = draft.link
    const patch = (fields: Partial<typeof l>) => setDraft({...draft, link: {...l, ...fields}})
    return <>
      <label>使用作品<select aria-label="使用作品" autoFocus disabled={existing} value={l.workId} onChange={e => patch({workId: e.target.value})}>
        {works.filter(w => (existing && w.id === l.workId) || !graph.workLinks.some(link =>
          link.eventId === l.eventId && link.workId === w.id)).map(w => <option key={w.id} value={w.id}>{w.title}</option>)}</select></label>
      <label>使用方式<select aria-label="使用方式" value={l.usageRole} onChange={e => patch({usageRole: e.target.value as typeof l.usageRole})}>
        {Object.entries(usageRoles).map(([key, name]) => <option key={key} value={key}>{name}</option>)}</select></label>
      <label>作品使用说明<textarea aria-label="作品使用说明" rows={4} value={l.adaptationNote} onChange={e => patch({adaptationNote: e.target.value})}/></label>
      {l.usageRole === 'adapted' && <p className="ev-hint">可在这里记录作品如何呈现同一事实。改编若改变事实，请另建事件并记录来源。</p>}
    </>
  }
  const r = draft.relation
  const patch = (fields: Partial<typeof r>) => setDraft({...draft, relation: {...r, ...fields}})
  const options = graph.events.map(e => <option value={e.id} key={e.id}>{e.title}</option>)
  return <>
    <div className="ev-field-pair">
      <label>起点事件<select aria-label="起点事件" autoFocus value={r.sourceEventId} onChange={e => patch({sourceEventId: e.target.value})}>{options}</select></label>
      <label>终点事件<select aria-label="终点事件" value={r.targetEventId} onChange={e => patch({targetEventId: e.target.value})}>{options}</select></label>
    </div>
    <label>关系类型<select aria-label="关系类型" value={customType ? '' : r.relationType} onChange={e => {
      setCustomType(!e.target.value); patch({relationType: e.target.value})
    }}>{relationTypes.map(key => <option key={key} value={key}>{relationName(key)}</option>)}
      <option value="">自定义</option></select></label>
    {customType && <label>自定义关系类型<input value={r.relationType} onChange={e => patch({relationType: e.target.value})}/></label>}
    <label>事实依据<select aria-label="事实依据" value={String(r.isCanonical)} onChange={e => patch({isCanonical: e.target.value === 'true'})}>
      <option value="true">确定关系</option><option value="false">推测关系</option></select></label>
    <label>关系说明<textarea aria-label="关系说明" rows={4} value={r.description} onChange={e => patch({description: e.target.value})}/></label>
  </>
}

export function describeRecord(record: EditAction, graph: EventGraph, works: EventWorkspaceProps['works']) {
  switch (record.kind) {
    case 'putEvent': {
      const e = record.event
      return [e.title, e.eventCategory, '重要性 ' + e.importance + '/5', e.narrativeFunctions.join(' · '), e.description].filter(Boolean).join('\n')
    }
    case 'putRelation': {
      const r = record.relation
      const title = (id: string) => graph.events.find(e => e.id === id)?.title ?? '已移除事件'
      return [title(r.sourceEventId) + ' → ' + title(r.targetEventId), relationName(r.relationType),
        r.isCanonical ? '确定关系' : '推测关系', r.description].join('\n')
    }
    case 'putWorkLink': {
      const l = record.link
      return [works.find(w => w.id === l.workId)?.title, usageRoles[l.usageRole], l.adaptationNote].filter(Boolean).join('\n')
    }
  }
}
