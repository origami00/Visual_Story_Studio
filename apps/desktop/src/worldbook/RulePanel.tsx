import { useEffect, useMemo, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { RuleEditor, ruleModes as modes, ruleScopes as scopes } from './RuleEditor'
import { resolveRules, type RuleEntry } from './rules'
import type { RuleChange, SettingRule, WorldbookData } from './types'
import './rules.css'

const states = {
  active: '生效', overridden: '被替换', disabled: '已停用', directive: '停用指令', conflict: '待裁决', inactive: '不生效',
}

function options(items: readonly { id: string, name: string }[]) {
  const names = new Set<string>()
  const repeated = new Set<string>()
  for (const { name } of items) {
    if (names.has(name)) repeated.add(name)
    names.add(name)
  }
  return items.map(({ id, name }) =>
    <option key={id} value={id}>{repeated.has(name) ? name + ' · ' + id : name}</option>)
}

function RuleRow({ entry, focused, onTrace, onEdit }: { entry: RuleEntry; focused: boolean; onTrace?: (id:string)=>void; onEdit?: () => void }) {
  const { rule, state, explanation, chain } = entry
  const ref = useRef<HTMLDetailsElement>(null)
  useEffect(() => {
    if (focused && ref.current) {
      ref.current.open = true
      ref.current.querySelector('summary')?.focus()
    }
  }, [focused])
  return <details ref={ref} className="wb-rule" data-state={state} data-rule-id={rule.id} data-entity-kind="settingRule" data-entity-id={rule.id}>
    <summary>
      <span className="wbr-scope">{scopes[rule.ruleScope]}</span>
      <strong data-search-field="title">{rule.name}</strong>
      <small>{modes[rule.inheritanceMode]}</small>
      <span className="wbr-state">{states[state]}</span>
    </summary>
    <div className="wbr-details">
      {onTrace && <button type="button" onClick={()=>onTrace(rule.id)}>追溯此规则</button>}
      {onEdit && <button type="button" onClick={onEdit}>编辑规则</button>}
      {rule.description && <p data-search-field="description">{rule.description}</p>}
      <dl>
        <dt>来源链</dt><dd>{chain.map(label).join(' → ')}</dd>
        <dt>生效说明</dt><dd>{explanation}</dd>
        {rule.conditions && <><dt>条件</dt><dd>{rule.conditions}</dd></>}
        {rule.consequences && <><dt>后果</dt><dd>{rule.consequences}</dd></>}
        {rule.resolutionNote && <><dt>裁决记录</dt><dd>{rule.resolutionNote}</dd></>}
        <dt>规则集</dt><dd>{rule.ruleSetId} · 优先级 {rule.priority}</dd>
        <dt>规则标识</dt><dd>{rule.id} · r{rule.revision}</dd>
      </dl>
    </div>
  </details>
}

function label(rule: SettingRule) {
  return scopes[rule.ruleScope] + ' · ' + rule.name
}

export function RulePanel({ data, disabled = false, readOnly = true, initialRuleId, onTrace, onDirtyChange, onSubmit }: {
  data: WorldbookData; disabled?: boolean; readOnly?: boolean; initialRuleId?: string
  onTrace?: (id:string)=>void
  onDirtyChange?: (dirty: boolean) => void; onSubmit?: (change: RuleChange) => void
}) {
  const initial = data.rules.find(rule => rule.id === initialRuleId)
  const [world, chooseWorld] = useState(initial?.worldId ?? data.timelines.find(t => t.id === initial?.timelineId)?.worldId ?? '')
  const [timeline, chooseTimeline] = useState(initial?.timelineId ?? '')
  const [draft, setDraft] = useState<{ original?: SettingRule }>()
  function edit(original?: SettingRule) {
    if (disabled || readOnly || draft) return
    setDraft({ original })
    onDirtyChange?.(true)
  }
  const [onlyConflicts, filter] = useState(false)
  const result = useMemo(() => {
    try {
      return resolveRules(data, world || null, timeline || null)
    } catch (error) {
      return { error: error instanceof Error ? error.message : '无法读取当前作用域的规则。' }
    }
  }, [data, world, timeline])
  if ('error' in result) return <div className="wb-rules" role="alert">{result.error}</div>
  const lines = data.timelines.filter(t => t.worldId === world)
  const { effective, entries, conflicts } = result
  const visible = onlyConflicts ? entries.filter(e => e.state === 'conflict') : entries
  const names = new Map(entries.map(({ rule }) => [rule.id, label(rule)]))
  if (draft && onSubmit) return <section className="wb-rules" aria-label="世界运行规则">
    <RuleEditor data={data} original={draft.original} selectedWorld={world || null}
      selectedTimeline={timeline || null} disabled={disabled} readOnly={readOnly} onSubmit={onSubmit}
      onCancel={() => { setDraft(undefined); onDirtyChange?.(false) }}/>
  </section>
  return <section className="wb-rules" aria-label="世界运行规则">
    <div className="wbr-tools">
      <label><Icon name="world" size={14}/>世界
        <select aria-label="规则适用世界" value={world}
          onChange={event => { chooseWorld(event.currentTarget.value); chooseTimeline('') }}>
          <option value="">项目通用</option>{options(data.worlds)}
        </select>
      </label>
      <label><Icon name="clockLine" size={14}/>时间线
        <select aria-label="规则适用时间线" value={timeline} disabled={!lines.length}
          onChange={event => chooseTimeline(event.currentTarget.value)}>
          <option value="">{!world ? '请先选择世界' : '世界通用'}</option>{options(lines)}
        </select>
      </label>
    </div>
    {!readOnly && onSubmit && <div className="wbr-actions"><button type="button" disabled={disabled}
      onClick={() => edit()}><Icon name="plus" size={14}/>新建规则</button></div>}
    <div className="wbr-filter" role="group" aria-label="规则筛选">
      <button type="button" aria-pressed={!onlyConflicts} onClick={() => filter(false)}>全部规则</button>
      <button type="button" aria-pressed={onlyConflicts} onClick={() => filter(true)}>仅看冲突</button>
      <small role="status">生效 {effective.length} · 冲突 {conflicts.length}</small>
    </div>
    <div className="wbr-list">
      {conflicts.length > 0 && <ul aria-label="待裁决冲突">
        {conflicts.map(c => <li key={JSON.stringify(c.ruleIds)}>
          <Icon name="warning" size={14}/>
          <div><b>{c.ruleIds.map(id => names.get(id) + '（' + id + '）').join(' 与 ')}</b>
            <p>{c.reason}</p>
          </div>
        </li>)}
      </ul>}
      {visible.map(entry => <RuleRow key={entry.rule.id} entry={entry} onTrace={disabled?undefined:onTrace} focused={entry.rule.id===initialRuleId} onEdit={readOnly || disabled || !onSubmit ? undefined : () => edit(entry.rule)}/>)}
      {!visible.length && <p className="wbr-empty">{onlyConflicts ? '当前范围没有待裁决的冲突。' : '当前范围还没有适用规则。'}</p>}
    </div>
  </section>
}
