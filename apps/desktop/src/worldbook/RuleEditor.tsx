import { useRef, useState } from 'react'
import { Icon } from '../Icons'
import type { RuleChange, RuleFields, RuleValues, SettingRule, WorldbookData } from './types'

export const ruleScopes = { project: '项目', world: '世界', timeline: '时间线' }
export const ruleModes = { inherit: '默认继承', override: '替换', extend: '扩展', disable: '停用' }
type TextFields = Omit<RuleFields, 'conditionValues' | 'consequenceValues' | 'priority'> & {
  conditions: string
  consequences: string
  priority: string
}
interface Props {
  data: WorldbookData
  original?: SettingRule
  selectedWorld: string | null
  selectedTimeline: string | null
  disabled: boolean
  readOnly: boolean
  onCancel: () => void
  onSubmit: (command: RuleChange) => void
}

function ruleValues(input: string): RuleValues {
  const value: unknown = input.trim() ? JSON.parse(input) : {}
  if (!value || typeof value !== 'object' || Array.isArray(value) ||
      Object.entries(value).some(([key, next]) => key.trim() !== key || !key ||
        /[\p{Cc}\p{Cs}]/u.test(key) || typeof next === 'object' && next !== null ||
        typeof next === 'number' && (!Number.isFinite(next) || Math.abs(next) > Number.MAX_SAFE_INTEGER))) {
    throw new Error('条件和后果须是 JSON 对象，每个键对应一项文字、数字、布尔值或 null。')
  }
  return value as RuleValues
}

function initialFields(original: SettingRule | undefined, world: string | null, timeline: string | null): TextFields {
  if (!original) return {
    ruleScope: timeline ? 'timeline' : world ? 'world' : 'project',
    worldId: timeline ? null : world, timelineId: timeline,
    ruleSetId: '', name: '', description: '', inheritanceMode: 'inherit', supersedesRuleId: null, priority: '0',
    conditions: '{}', consequences: '{}',
  }
  return {
    ruleScope: original.ruleScope, worldId: original.worldId, timelineId: original.timelineId,
    ruleSetId: original.ruleSetId, name: original.name, description: original.description,
    inheritanceMode: original.inheritanceMode, supersedesRuleId: original.supersedesRuleId,
    priority: String(original.priority), conditions: JSON.stringify(original.conditionValues ?? {}, null, 2),
    consequences: JSON.stringify(original.consequenceValues ?? {}, null, 2),
  }
}

export function RuleEditor({ data, original, selectedWorld, selectedTimeline, disabled, readOnly, onCancel, onSubmit }: Props) {
  const [fields, setFields] = useState(() => initialFields(original, selectedWorld, selectedTimeline))
  const [error, setError] = useState('')
  const composing = useRef(false)
  const locked = disabled || readOnly
  const matchesWorld = fields.ruleScope === 'world'
    ? fields.worldId
    : data.timelines.find(t => t.id === fields.timelineId)?.worldId
  const worlds = data.worlds.filter(world => !world.archived)
  const lines = data.timelines.filter(t => !t.archived && worlds.some(w => w.id === t.worldId))
  const sources = data.rules.filter(rule => fields.ruleScope !== 'project' && (rule.ruleScope === 'project' ||
    fields.ruleScope === 'timeline' && rule.ruleScope === 'world' && rule.worldId === matchesWorld))
  const disableRule = fields.inheritanceMode === 'disable'

  function update(next: Partial<TextFields>) {
    setError('')
    setFields(old => ({ ...old, ...next }))
  }

  function submit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (locked || composing.current) return
    try {
      const { conditions, consequences, priority: number, ...rest } = fields
      const priority = Number(number)
      if (!number.trim() || !Number.isSafeInteger(priority)) throw new Error('优先级须填写整数。')
      if (!rest.name.trim() || !rest.ruleSetId.trim()) throw new Error('请填写规则名称和规则集。')
      if (rest.ruleScope === 'world' && !rest.worldId || rest.ruleScope === 'timeline' && !rest.timelineId)
        throw new Error('请选择规则所属的世界或时间线。')
      if (rest.inheritanceMode !== 'inherit' && !sources.some(source => source.id === rest.supersedesRuleId))
        throw new Error('请选择当前作用域适用的上级规则。')
      const conditionValues = disableRule ? {} : ruleValues(conditions)
      const consequenceValues = disableRule ? {} : ruleValues(consequences)
      onSubmit({ kind: 'saveRule', projectId: data.projectId, snapshot: data.snapshot,
        ruleId: original?.id ?? null, revision: original?.revision ?? null,
        fields: { ...rest, ruleSetId: rest.ruleSetId.trim(), priority, conditionValues, consequenceValues } })
    } catch (cause) {
      setError(cause instanceof SyntaxError ? '条件或后果的 JSON 格式有误。' :
        cause instanceof Error ? cause.message : '请核对规则内容。')
    }
  }

  return <form className="wbr-editor" aria-label={original ? '编辑运行规则' : '新建运行规则'} onSubmit={submit}
    onCompositionStart={() => { composing.current = true }}
    onCompositionEnd={() => { composing.current = false }}
    onPointerDownCapture={event => {
      if (composing.current && (event.target as Element).closest('button,select')) event.preventDefault()
    }}
    onKeyDown={event => {
      event.stopPropagation()
      if (!(event.ctrlKey || event.metaKey) || event.code !== 'KeyS') return
      event.preventDefault()
      if (!event.repeat && !event.nativeEvent.isComposing && !composing.current && !locked)
        event.currentTarget.requestSubmit()
    }}>
    <fieldset disabled={disabled}>
      <legend>{original ? '编辑运行规则' : '新建运行规则'}</legend>
      <div className="wbr-editor-grid">
        <label>规则名称<input autoFocus aria-label="规则名称" value={fields.name} readOnly={readOnly} onChange={e => update({ name: e.target.value })}/></label>
        <label>规则集<input aria-label="规则集" value={fields.ruleSetId} readOnly={readOnly} onChange={e => update({ ruleSetId: e.target.value })}/></label>
        <label>规则范围<select aria-label="规则范围" value={fields.ruleScope} disabled={!!original || locked}
          onChange={event => {
            const ruleScope = event.target.value as RuleFields['ruleScope']
            update({ruleScope, worldId: ruleScope === 'world' ? selectedWorld : null,
              timelineId: ruleScope === 'timeline' ? selectedTimeline : null, inheritanceMode:'inherit', supersedesRuleId:null})
          }}>
          {Object.entries(ruleScopes).map(([key,title]) => <option key={key} value={key}>{title}</option>)}
        </select></label>
        {fields.ruleScope === 'world' && <label>所属世界<select aria-label="规则所属世界" value={fields.worldId ?? ''}
          disabled={!!original || locked} onChange={e => update({ worldId:e.target.value || null, supersedesRuleId:null })}>
          <option value="">请选择世界</option>
          {worlds.map(world => <option key={world.id} value={world.id}>{world.name}</option>)}
        </select></label>}
        {fields.ruleScope === 'timeline' && <label>所属时间线<select aria-label="规则所属时间线" value={fields.timelineId ?? ''}
          disabled={!!original || locked} onChange={e => update({ timelineId:e.target.value || null, supersedesRuleId:null })}>
          <option value="">请选择时间线</option>
          {lines.map(line => <option key={line.id} value={line.id}>{worlds.find(world => world.id===line.worldId)?.name} · {line.name}</option>)}
        </select></label>}
        <label>优先级<input aria-label="规则优先级" type="number" step="1" value={fields.priority} readOnly={readOnly}
          onChange={e => update({ priority:e.target.value })}/></label>
        <label>继承方式<select aria-label="继承方式" value={fields.inheritanceMode} disabled={locked || fields.ruleScope==='project'}
          onChange={e => update({ inheritanceMode:e.target.value as RuleFields['inheritanceMode'], supersedesRuleId:null })}>
          {Object.entries(ruleModes).map(([key,title]) => <option key={key} value={key}>{title}</option>)}
        </select></label>
        {fields.inheritanceMode !== 'inherit' && <label>来源规则<select aria-label="来源规则" value={fields.supersedesRuleId ?? ''}
          disabled={locked} onChange={e => {
            const source = sources.find(rule => rule.id === e.target.value)
            update({ supersedesRuleId:source?.id ?? null, ruleSetId: source?.ruleSetId ?? fields.ruleSetId })
          }}>
          <option value="">请选择上级规则</option>
          {sources.map(rule => <option key={rule.id} value={rule.id}>{ruleScopes[rule.ruleScope]} · {rule.name}</option>)}
        </select></label>}
      </div>
      <label>规则说明<textarea aria-label="规则说明" rows={2} value={fields.description} readOnly={readOnly}
        onChange={e => update({description:e.target.value})}/></label>
      {!disableRule && <div className="wbr-editor-grid">
        <label>条件（JSON）<textarea aria-label="规则条件" rows={4} value={fields.conditions} readOnly={readOnly}
          placeholder={'{"时段":"夜间"}'} onChange={e => update({conditions:e.target.value})}/></label>
        <label>后果（JSON）<textarea aria-label="规则后果" rows={4} value={fields.consequences} readOnly={readOnly}
          placeholder={'{"可通行":false}'} onChange={e => update({consequences:e.target.value})}/></label>
      </div>}
    </fieldset>
    {error && <p role="alert">{error}</p>}
    <div className="wbr-editor-actions">
      <button type="button" disabled={disabled} onClick={() => { if (!composing.current) onCancel() }}>取消规则编辑</button>
      <button type="submit" disabled={locked} aria-keyshortcuts="Control+S"><Icon name="save" size={14}/>保存规则</button>
    </div>
  </form>
}
