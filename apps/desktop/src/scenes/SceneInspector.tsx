import { useId, useMemo, useRef } from 'react'
import { Icon } from '../Icons'
import { applyEditorChange, editorText } from '../lineEndings'
import { draftProblem, referenceChoices } from './draft'
import type { ReferenceKind, SceneBoardData, SceneFields, SceneJump, SceneNode } from './types'
import './inspector.css'

type Props = {
  board: SceneBoardData
  node: SceneNode
  draft: SceneFields
  onChange: (next: SceneFields) => void
  onSave: () => void
  onDiscard: () => void
  onJump?: SceneJump
  disabled: boolean
  dirty: boolean
}

const links = [
  ['character', 'characterIds', '出场人物'],
  ['event', 'eventIds', '关联事件'],
  ['document', 'documentIds', '关联正文'],
] as const

export function SceneInspector({ board, node, draft, onChange, onSave, onDiscard, onJump, disabled, dirty }: Props) {
  const choices = useMemo(() => referenceChoices(board), [board])
  const problem = draftProblem(board, draft, choices)
  const hint = useId()
  const composing = useRef<string | null>(null)
  const canSave = dirty && !disabled && !problem

  function multiline(key: 'summary' | 'goal' | 'conflict' | 'outcome' | 'time' | 'place', label: string, rows = 2) {
    return <label>{label}
      <textarea aria-label={label} disabled={disabled} rows={rows} value={editorText(draft[key])}
        onChange={e => onChange({ ...draft, [key]: applyEditorChange(draft[key], e.currentTarget.value) })}/>
    </label>
  }

  return <aside className="sc-inspector" aria-label="场景详情"
    onCompositionStart={() => { composing.current = node.id }}
    onCompositionEnd={() => { composing.current = null }}
    onPointerDownCapture={e => {
      if (composing.current === node.id && (e.target as Element).closest('button,select')) e.preventDefault()
    }}
    onClickCapture={e => {
      if (composing.current === node.id && (e.target as Element).closest('button,select')) {
        e.preventDefault()
        e.stopPropagation()
      }
    }}
    onKeyDown={e => {
      const ime = composing.current === node.id || e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229
      if (ime) e.stopPropagation()
      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 's') {
        e.preventDefault()
        e.stopPropagation()
        if (!ime && !e.repeat && canSave) onSave()
      }
    }}>
    <div className="sci-heading">
      <Icon name="film"/><strong>场景详情</strong>{dirty && <small>未保存</small>}
    </div>
    <div className="sci-body" key={node.id}>
      <label>场景标题
        <input type="text" autoComplete="off" disabled={disabled} value={draft.title}
          aria-invalid={problem.includes('标题')} aria-describedby={problem ? hint : undefined}
          onChange={e => onChange({ ...draft, title: e.currentTarget.value })}/>
      </label>
      <div className="sci-pair">
        <label>状态
          <select value={draft.status} disabled={disabled}
            onChange={e => onChange({ ...draft, status: e.currentTarget.value })}>
            {!board.statuses.some(item => item.id === draft.status) &&
              <option value={draft.status} disabled>请选择状态</option>}
            {board.statuses.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
          </select>
        </label>
        <label><span>进度 <b>{draft.progress}%</b></span>
          <input type="range" aria-label="进度" min={0} max={100} step={1} disabled={disabled}
            aria-valuetext={draft.progress + '%'} value={draft.progress}
            onChange={e => onChange({ ...draft, progress: e.currentTarget.valueAsNumber })}/>
        </label>
      </div>
      <div className="sci-pair">
        {multiline('time', '时间', 1)}
        {multiline('place', '地点', 1)}
      </div>
      {multiline('summary', '场景摘要', 3)}
      {multiline('goal', '目标')}
      {multiline('conflict', '冲突')}
      {multiline('outcome', '结果')}
      {links.map(([kind, key, label]) =>
        <References key={kind} kind={kind} label={label} choices={choices[kind]} selected={draft[key]}
          disabled={disabled || !!board.readOnlyReferences?.includes(kind)} onJump={onJump} change={ids => onChange({ ...draft, [key]: ids })}/>)}
      {board.readOnlyReferences?.includes('document') && <p className="sci-problem">章节关联可从骨架的“关联正文”管理；人物与事件呈现请使用下方正式关联面板。</p>}
    </div>
    {problem && <p className="sci-problem" id={hint} role="alert">{problem}</p>}
    <div className="sci-actions">
      <button type="button" disabled={disabled || !dirty} onClick={onDiscard}>放弃修改</button>
      <button type="button" disabled={!canSave} aria-keyshortcuts="Control+S" title="保存场景 (Ctrl+S)"
        onClick={onSave}><Icon name="saved" size={14}/>保存场景</button>
    </div>
  </aside>
}

function References({ label, kind, choices, selected, change, onJump, disabled }: {
  label: string
  kind: ReferenceKind
  choices: ReadonlyMap<string, string>
  selected: readonly string[]
  change: (ids: string[]) => void
  onJump?: SceneJump
  disabled: boolean
}) {
  const options = useMemo(() => {
    const linked = new Set(selected)
    return [...choices].filter(([id]) => !linked.has(id))
      .map(([id, name]) => <option key={id} value={id}>{name}</option>)
  }, [choices, selected])
  return <div className="sci-links" role="group" aria-label={label}>
    <label>{label}
      <select value="" disabled={disabled || !options.length} aria-label={'添加' + label}
        onChange={e => {
          const id = e.currentTarget.value
          if (choices.has(id) && !selected.includes(id)) change([...selected, id])
        }}>
        <option disabled value="">{options.length ? '选择添加…' : choices.size ? '已全部关联' : '暂无可选项'}</option>
        {options}
      </select>
    </label>
    {selected.map((id, index) => {
      const name = choices.get(id) ?? '关联已失效'
      return <div key={id + '/' + index} className="sci-item">
        <bdi>{name}</bdi>
        {onJump && choices.has(id) && <button type="button" aria-label={'定位 ' + name} title={'定位 ' + name}
          disabled={disabled} onClick={() => onJump(kind, id)}><Icon name="focus" size={14}/></button>}
        <button type="button" aria-label={'移除 ' + name} title={'移除 ' + name} disabled={disabled}
          onClick={() => change(selected.filter((_, i) => i !== index))}><Icon name="close" size={14}/></button>
      </div>
    })}
  </div>
}
