// In-memory host for the isolated browser test. It never opens a native project.
import { createRoot } from 'react-dom/client'
import { useState, useRef } from 'react'
import '../src/studio.css'
import { Worldbook, type SettingRule, type WorldbookCommand, type WorldbookData } from '../src/worldbook'

const projectId = 'test'
const base = { projectId, revision: 1 }
const rule: SettingRule = {
  ...base, id: 'all', name: '潮汐律', description: '每月两次大潮。', ruleScope: 'project',
  worldId: null, timelineId: null, ruleSetId: 'tide', inheritanceMode: 'inherit', supersedesRuleId: null,
  priority: 4, conflictStatus: 'clear', resolutionNote: null, conditions: '满月或新月',
  consequences: '浮桥开放', conflictsWith: [],
}
const port = {
  ...base, id: 'pier', revision: 3, entityType: '地理位置', name: '白潮渡口', worldId: 'coast',
  description: '城北最后一处靠船的地方。\n\n潮水漫过第三阶石梯时，摆渡人会在钟楼顶挂起一盏蓝灯。',
  attributes: [{ name: '开放时间', value: '夜潮至天亮' }, { name: '往返船费', value: '两枚铜贝' },
    { name: '通往', value: '远岸群岛' }],
  sources: ['第一卷 · 旧城水道手记', '渡船时刻表，第七版'],
}
const initial: WorldbookData = {
  projectId, snapshot: 'v1',
  worlds: [
    { ...base, id: 'coast', worldType: 'main', parentWorldId: null, name: '雾海',
      description: '由潮汐连接的群岛。每年有三十晚，海水会向天空倒流。' },
    { ...base, id: 'sky', worldType: 'parallel', parentWorldId: 'coast', name: '云上城', description: '倒映的城。' },
  ],
  calendars: [{ id: 'cal', projectId, worldId: 'coast', name: '潮历', epoch: '初潮元年', units: '潮年、月、日', conversion: null }],
  timelines: [{ id: 'late', projectId, worldId: 'coast', name: '落潮之后' }],
  entities: [
    port,
    { ...base, id: 'people', name: '守灯人协会', entityType: '组织及势力', worldId: null,
      description: '掌管夜航信号。', attributes: [], sources: [] },
    { ...base, id: 'dock', name: '反光码头', entityType: '地理位置', worldId: 'sky',
      description: '只接待倒影。', attributes: [], sources: [] },
    { ...base, id: 'bell', name: '听潮钟', entityType: '物品及道具', worldId: 'coast',
      description: '黄铜铸成。', attributes: [], sources: [] },
  ],
  targets: [
    { projectId, type: 'work', id: 'a', name: '雾港来信', worldId: 'coast', workId: null },
    { projectId, type: 'work', id: 'b', name: '月亮下沉时', worldId: 'sky', workId: null },
    { projectId, type: 'document', id: 'b', name: '浮桥笔记', worldId: 'coast', workId: 'a' },
  ],
  usages: [{ projectId, id: 'use', loreEntityId: 'pier', targetType: 'work', targetId: 'a',
    alias: '蓝灯口', usageRole: '故乡', contextNote: '当地船工的称呼' }],
  relations: [{ projectId, id: 'cross', sourceEntityId: 'pier', targetEntityId: 'dock',
    relationType: '倒影', description: '潮汐把两个码头连接起来。' }],
  rules: [
    rule,
    { ...rule, id: 'exception', name: '雾海特例', ruleScope: 'world', worldId: 'coast',
      supersedesRuleId: 'all', inheritanceMode: 'override', description: '蓝灯亮起才能通行。' },
    { ...rule, id: 'stop', name: '落潮封航', ruleScope: 'timeline', timelineId: 'late',
      inheritanceMode: 'disable', supersedesRuleId: 'exception' },
    { ...rule, id: 'a', name: '鸣钟通航', ruleScope: 'world', worldId: 'sky', conflictsWith: ['b'] },
    { ...rule, id: 'b', name: '鸣钟停航', ruleScope: 'world', worldId: 'sky', conflictsWith: ['a'] },
  ],
  history: [{ id: 'r2', projectId, entityId: 'pier', revision: 2, reason: '改写夜航信号',
    fields: { ...port, description: '早期设定，摆渡人使用白灯。' } }],
  proposals: [],
}

function apply(prev: WorldbookData, c: WorldbookCommand, id: string): WorldbookData {
  const next = { ...prev, snapshot: id }
  if (prev.snapshot !== c.snapshot || c.projectId !== prev.projectId) throw new Error('版本已变化。')
  switch (c.kind) {
    case 'saveWorld':
      return { ...next, worlds: c.worldId ? prev.worlds.map(w => w.id === c.worldId ?
        { ...w, ...c.fields, revision: w.revision + 1 } : w) : [...prev.worlds, { ...base, ...c.fields, id }] }
    case 'saveRule': {
      const fields = { ...c.fields, conditions: JSON.stringify(c.fields.conditionValues),
        consequences: JSON.stringify(c.fields.consequenceValues) }
      return { ...next, rules: c.ruleId ? prev.rules.map(rule => rule.id === c.ruleId ?
        { ...rule, ...fields, revision: rule.revision + 1 } : rule) : [...prev.rules,
          { ...base, ...fields, id, conflictStatus: 'clear', resolutionNote: null, conflictsWith: [] }] }
    }
    case 'relate':
      return { ...next, relations: [...prev.relations, { projectId, id, sourceEntityId: c.entityId,
        targetEntityId: c.targetEntityId, relationType: c.relationType, description: c.description }] }
    case 'use':
      return { ...next, usages: [...prev.usages, { projectId, id, loreEntityId: c.entityId, targetId: c.targetId,
        targetType: c.targetType, usageRole: c.usageRole, alias: c.alias, contextNote: c.contextNote }] }
    case 'propose':
      return { ...next, proposals: [...prev.proposals, { ...base, id, fields: c.fields,
        entityId: c.entityId, baseRevision: c.baseRevision, stage: 'proposal' }] }
  }
  const proposal = prev.proposals.find(p => p.id === c.proposalId && p.revision === c.revision)
  if (!proposal) throw new Error('提案版本不符。')
  if (c.kind === 'requestReview') return { ...next, proposals: prev.proposals.map(p => p.id === proposal.id ?
    { ...p, stage: 'pending', revision: p.revision + 1 } : p) }
  next.proposals = prev.proposals.filter(p => p.id !== proposal.id)
  if (c.kind === 'reject') return next
  if (proposal.stage !== 'pending') throw new Error('未进入待确认阶段。')
  if (!proposal.entityId) return { ...next, entities: [...prev.entities, { ...base, ...proposal.fields, id }] }
  const current = prev.entities.find(e => e.id === proposal.entityId)
  if (!current || current.revision !== proposal.baseRevision) throw new Error('原始版本不符。')
  return { ...next, entities: prev.entities.map(e => e.id === proposal.entityId ?
    { ...e, ...proposal.fields, revision: e.revision + 1 } : e),
    history: [...prev.history, { id, projectId, entityId: current.id, fields: current,
      revision: current.revision, reason: '已确认提案' }] }
}

function Fixture() {
  const [data, setData] = useState(initial)
  const [locked, setLocked] = useState(false)
  const [guard, setGuard] = useState(false)
  const [jump, setJump] = useState('')
  const [calls, setCalls] = useState(0)
  const [mode, setMode] = useState('')
  const sequence = useRef(1)
  const release = useRef<() => void>(() => {})
  const next = () => 'v' + ++sequence.current
  async function commit(c: WorldbookCommand) {
    setCalls(n => n + 1)
    if (mode === 'fail') throw new Error('写入失败，草稿仍在。')
    const update = apply(data, c, next())
    if (mode === 'lateData') release.current = () => setData(update)
    else setData(update)
    if (mode === 'lateAck') await new Promise<void>(resolve => { release.current = resolve })
  }
  return <main className="studio">
    <div hidden>
      <button id="readOnly" onClick={() => setLocked(!locked)}/>
      <button id="release" onClick={() => release.current()}/>
      <button id="refresh" onClick={() => setData({ ...data, snapshot: next() })}/>
      <button id="bump" onClick={() => setData({ ...data, snapshot: next(),
        entities: data.entities.map(e => ({ ...e, revision: e.revision + 1 })) })}/>
      {['fail', 'lateData', 'lateAck', 'normal'].map(v => <button id={v} key={v} onClick={() => setMode(v)}/>)}
      <output id="state">{JSON.stringify({ data, guard, jump, calls })}</output>
    </div>
    <Worldbook data={data} onCommit={locked ? undefined : commit}
      onProtectedChange={setGuard} onJump={t => setJump(t.type + '/' + t.id)}/>
  </main>
}
createRoot(document.getElementById('root')!).render(<Fixture/>)
