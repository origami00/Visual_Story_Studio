import { useId, useLayoutEffect, useMemo, useRef } from 'react'
import { Icon } from '../Icons'
import { applyEditorChange, editorText } from '../lineEndings'
import { loreFields, validateLore, worldNames } from './catalog'
import type { LoreFields, WorldbookData } from './types'
import './lore.css'

type Props = {
  data: WorldbookData
  draft: LoreFields
  onChange: (next: LoreFields) => void
  onSubmit: () => void
  onCancel: () => void
  disabled: boolean
}

// Suggestions, not an enum. A project's own categories can be entered verbatim.
const examples = ['世界概念', '历史背景', '组织及势力', '地理位置', '能力体系', '物品及道具', '生物及种族', '技术体系']

function issue(data: WorldbookData, draft: LoreFields) {
  try {
    validateLore(data, draft)
    return ''
  } catch (error) {
    return error instanceof Error ? error.message : '请检查设定内容。'
  }
}

export function LoreEditor({ data, draft, onChange, onSubmit, onCancel, disabled }: Props) {
  const composing = useRef(false)
  const focus = useRef<'attribute' | 'source' | null>(null)
  const lastAttribute = useRef<HTMLInputElement>(null)
  const lastSource = useRef<HTMLTextAreaElement>(null)
  const listId = useId()
  const hintId = useId()
  const problem = issue(data, draft)
  const worlds = useMemo(() => worldNames(data), [data])
  const categories = useMemo(() => new Set([...examples,
    ...data.entities.filter(e => e.projectId === data.projectId).map(e => e.entityType)]), [data])
  const { attributes, sources } = draft

  useLayoutEffect(() => {
    if (focus.current === 'attribute') lastAttribute.current?.focus()
    if (focus.current === 'source') lastSource.current?.focus()
    focus.current = null
  }, [attributes.length, sources.length])

  function update(patch: Partial<LoreFields>) {
    if (!disabled) onChange(loreFields({ ...draft, ...patch }))
  }
  function changeAttribute(i: number, name: string, value: string) {
    const rows = [...attributes]
    rows[i] = { name, value }
    update({ attributes: rows })
  }
  function submit() {
    if (!disabled && !problem && !composing.current) onSubmit()
  }

  return <section className="wb-lore" aria-label="设定提案"
    onCompositionStart={() => { composing.current = true }}
    onCompositionEnd={() => { composing.current = false }}
    onPointerDownCapture={event => {
      if (composing.current && (event.target as Element).closest('button,select')) event.preventDefault()
    }}
    onClickCapture={event => {
      if (composing.current && (event.target as Element).closest('button,select')) {
        event.preventDefault()
        event.stopPropagation()
      }
    }}
    onKeyDown={event => {
      event.stopPropagation()
      if (composing.current || event.nativeEvent.isComposing || event.keyCode === 229) return
      if ((event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && event.key === 'Enter') {
        event.preventDefault()
        if (!event.repeat) submit()
      }
    }}>
    <div className="wb-lore-body">
      <label>设定名称
        <input value={draft.name} disabled={disabled} autoComplete="off" aria-describedby={hintId}
          placeholder="输入名称" onChange={e => update({ name: e.currentTarget.value })}/>
      </label>
      <div className="wb-lore-scope">
        <label>设定分类
          <input list={listId} value={draft.entityType} autoComplete="off" disabled={disabled}
            placeholder="选择或填写自定义分类" onChange={e => update({ entityType: e.currentTarget.value })}/>
          <datalist id={listId}>{[...categories].map(c => <option key={c} value={c}/>)}</datalist>
        </label>
        <label>归属世界
          <select aria-label="归属世界" value={draft.worldId ?? ''} disabled={disabled}
            onChange={e => update({ worldId: e.currentTarget.value || null })}>
            <option value="">项目通用</option>
            {draft.worldId !== null && !worlds.get(draft.worldId) &&
              <option value={draft.worldId} disabled>原世界已失效</option>}
            {[...worlds].map(([id, name]) => name && <option key={id} value={id}>{name}</option>)}
          </select>
        </label>
      </div>
      <label>设定描述
        <textarea aria-label="设定描述" value={editorText(draft.description)} rows={5} disabled={disabled}
          placeholder="记录背景、特征与适用范围…" onChange={e =>
            update({ description: applyEditorChange(draft.description, e.currentTarget.value) })}/>
      </label>
      <div role="group" aria-label="自定义属性">
        <div className="wb-lore-heading">
          <strong>自定义属性</strong>
          <button type="button" disabled={disabled} onClick={() => {
            focus.current = 'attribute'
            update({ attributes: [...attributes, { name: '', value: '' }] })
          }}><Icon name="plus" size={14}/>添加属性</button>
        </div>
        {attributes.map(({ name, value }, i) => <div key={i} className="wb-lore-row">
          <input ref={i === attributes.length - 1 ? lastAttribute : null} disabled={disabled}
            aria-label={'属性名 ' + (i + 1)} placeholder="属性名" autoComplete="off" value={name}
            onChange={e => changeAttribute(i, e.currentTarget.value, value)}/>
          <textarea disabled={disabled} rows={1} aria-label={'属性值 ' + (i + 1)}
            placeholder="属性值" value={editorText(value)}
            onChange={e => changeAttribute(i, name, applyEditorChange(value, e.currentTarget.value))}/>
          <button type="button" disabled={disabled} aria-label={'移除属性 ' + (i + 1)} title="移除属性"
            onClick={() => update({ attributes: attributes.filter((_, index) => index !== i) })}>
            <Icon name="minus" size={14}/>
          </button>
        </div>)}
      </div>
      <div role="group" aria-label="设定来源">
        <div className="wb-lore-heading">
          <strong>设定来源</strong>
          <button type="button" disabled={disabled} onClick={() => {
            focus.current = 'source'
            update({ sources: [...sources, ''] })
          }}><Icon name="plus" size={14}/>添加来源</button>
        </div>
        {sources.map((source, i) => <div key={i} className="wb-lore-row wb-lore-source">
          <textarea ref={i === sources.length - 1 ? lastSource : null} disabled={disabled} rows={1}
            aria-label={'来源 ' + (i + 1)} placeholder="填写出处或章节" value={editorText(source)}
            onChange={e => {
              const rows = [...sources]
              rows[i] = applyEditorChange(source, e.currentTarget.value)
              update({ sources: rows })
            }}/>
          <button type="button" disabled={disabled} aria-label={'移除来源 ' + (i + 1)} title="移除来源"
            onClick={() => update({ sources: sources.filter((_, index) => index !== i) })}>
            <Icon name="minus" size={14}/>
          </button>
        </div>)}
      </div>
    </div>
    <div className="wb-lore-actions">
      <small id={hintId} role="status" data-invalid={!!problem}>{problem || '提案经确认后才会写入正式设定。'}</small>
      <button type="button" disabled={disabled} onClick={onCancel}>取消</button>
      <button type="button" aria-keyshortcuts="Control+Enter" title="提交提案 (Ctrl+Enter)"
        disabled={disabled || !!problem} onClick={submit}>提交提案</button>
    </div>
  </section>
}
