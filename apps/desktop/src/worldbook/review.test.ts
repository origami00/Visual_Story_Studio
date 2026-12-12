import { expect, it } from 'vitest'
import type { LoreFields, LoreProposal, WorldbookData } from './types'
import { decideProposal, reviewProblem, validateReview, compareLore, findPublished } from './review'

const fields: LoreFields = {
  name: '南渡津', description: '初雪后封航。', entityType: '地点', worldId: null,
  attributes: [{ name: '旧名', value: '下渡' }], sources: ['渡船日志'],
}
const proposal: LoreProposal = {
  id: 'ticket', projectId: 'p', revision: 2, stage: 'proposal', entityId: 'port', baseRevision: 4,
  fields: { ...fields, description: '初雪后封航。\n\n仅余冰船。' },
}
const data: WorldbookData = {
  projectId: 'p', snapshot: 'v5', worlds: [], calendars: [], timelines: [], targets: [],
  relations: [], usages: [], rules: [], history: [], proposals: [proposal],
  entities: [{ ...fields, projectId: 'p', id: 'port', revision: 4 }],
}

it('requires a review transition before confirmation and never rewrites the source fact', () => {
  expect(() => decideProposal(data, 'ticket', 'confirm')).toThrow(/待确认/)
  expect(decideProposal(data, 'ticket', 'requestReview')).toEqual({
    kind: 'requestReview', snapshot: 'v5', projectId: 'p', proposalId: 'ticket',
    entityId: 'port', revision: 2, baseRevision: 4,
  })
  expect(data.entities[0].description).toBe('初雪后封航。')
  expect(data.proposals[0].stage).toBe('proposal')
})

const pending: LoreProposal = { ...proposal, stage: 'pending' }
const underReview = { ...data, proposals: [pending] }

it('binds confirmation to the unchanged project, proposal and canonical revision', () => {
  expect(decideProposal(underReview, 'ticket', 'confirm')).toEqual({
    kind: 'confirm', projectId: 'p', snapshot: 'v5', revision: 2,
    entityId: 'port', baseRevision: 4, proposalId: 'ticket',
  })
  const changed = { ...underReview, entities: [{ ...data.entities[0], revision: 5 }] }
  expect(reviewProblem(changed, pending)).toMatch(/版本/)
  expect(() => decideProposal(changed, 'ticket', 'confirm')).toThrow()
  expect(decideProposal(changed, 'ticket', 'reject').kind).toBe('reject')
  expect(() => decideProposal({ ...underReview, entities: [] }, 'ticket', 'confirm')).toThrow()
  expect(() => decideProposal(underReview, 'ticket', 'requestReview')).toThrow()
})

it('does not infer a replacement target from matching titles', () => {
  const fresh = { ...pending, entityId: null, baseRevision: null }
  expect(decideProposal({ ...data, proposals: [fresh] }, 'ticket', 'confirm').entityId).toBeNull()
})

it.each([
  { ...pending, projectId: 'other' }, { ...pending, revision: 0 },
  { ...pending, baseRevision: null }, { ...pending, entityId: null },
  { ...pending, fields: { ...fields, worldId: 'missing' } },
])('rejects invalid proposal boundaries before a review is shown (#%#)', broken => {
  expect(() => decideProposal({ ...data, proposals: [broken] }, 'ticket', 'confirm')).toThrow()
})

it('isolates canonical records, source revisions and review identities before display', () => {
  const history = { id: 'v2', projectId: 'p', entityId: 'port', fields, revision: 2, reason: '首卷' }
  expect(() => validateReview({ ...data, history: [history] })).not.toThrow()
  expect(() => validateReview({ ...data, history: [history, { ...history, id: 'v2-again' }] })).toThrow()
  expect(() => validateReview({ ...data, history: [{ ...history, projectId: 'x' }] })).toThrow()
  expect(() => validateReview({ ...data, history: [{ ...history, entityId: 'other' }] })).toThrow()
  expect(() => validateReview({ ...data, entities: [{ ...data.entities[0], projectId: 'x' }] })).toThrow()
  expect(() => validateReview({ ...data, proposals: [pending, pending] })).toThrow()
})

it('rejects unknown review actions and histories newer than the current fact', () => {
  const history = { id: 'future', projectId: 'p', entityId: 'port', fields, revision: 5, reason: '' }
  expect(() => validateReview({ ...data, history: [history] })).toThrow(/历史/)
  expect(() => decideProposal(data, 'ticket', 'other' as never)).toThrow()
})

it('preserves blank lines, ordered attributes and sources in the author comparison', () => {
  const next = { ...proposal.fields, attributes: [{ name: '旧名', value: '上渡' }], sources: ['🕯'] }
  const rows = compareLore(data, fields, next)
  expect(rows.map(row => row.label)).toEqual(['描述', '属性', '来源'])
  expect(rows[0].after).toBe('初雪后封航。\n\n仅余冰船。')
  expect(rows[1].after).toContain('上渡')
  expect(rows[2].before).toBe('渡船日志')
  expect(compareLore(data, fields, fields)).toEqual([])
})

it('visibly distinguishes worlds that share a label and sources split into separate entries', () => {
  const worlds = ['a', 'b'].map(id => ({ id, name: '同名', projectId: 'p', revision: 1,
    worldType: 'main' as const, description: '', parentWorldId: null }))
  const rows = compareLore({ ...data, worlds }, { ...fields, worldId: 'a', sources: ['甲\n乙'] },
    { ...fields, worldId: 'b', sources: ['甲', '乙'] })
  expect(rows.map(row => row.label)).toEqual(['归属世界', '来源'])
  for (const row of rows) expect(row.before).not.toBe(row.after)
})

it('follows only the exact published identity or one unambiguous addition, never the queue leader', () => {
  const old = [{ id: 'existing' }]
  const rows = [...old, { id: 'later' }]
  expect(findPublished(old, rows)).toBe('later')
  const many = [...rows, { id: 'parallel' }]
  expect(findPublished(old, many)).toBeUndefined()
  expect(findPublished(old, many, 'later')).toBe('later')
  expect(findPublished(old, many, 'missing')).toBeUndefined()
  expect(findPublished(old, many, 'existing')).toBeUndefined()
})
