import { expect, it } from 'vitest'
import { characterLoreReferences } from './characterLinks'
import type { WorldbookData } from './types'

const projectId = 'p'
const person = { projectId, id: 'same', revision: 2, name: '陆久', archived: false }
const world: WorldbookData = {
  projectId, snapshot: 'settings-8', worlds: [], calendars: [], timelines: [], rules: [], proposals: [], history: [],
  entities: [{ projectId, id: 'pier', revision: 3, entityType: '地点', name: '码头', description: '',
    sources: [], attributes: [], worldId: null }],
  relations: [],
  targets: [
    { projectId, id: 'same', type: 'character', workId: null, name: person.name, worldId: null },
    { projectId, id: 'same', type: 'work', workId: null, name: '雾港来信', worldId: null },
  ],
  usages: [
    { id: 'ref1', projectId, targetId: 'same', targetType: 'character', loreEntityId: 'pier',
      alias: '', usageRole: '出生地', contextNote: '人物小传' },
    { id: 'ref2', projectId, targetId: 'same', targetType: 'work', loreEntityId: 'pier',
      alias: '浮桥', usageRole: '背景', contextNote: '作品局部称谓' },
  ],
}

it('creates reverse evidence only for explicit character references even if a work has the same ID', () => {
  expect(characterLoreReferences(world)).toEqual([{
    id: 'ref1', projectId, characterId: 'same', type: 'lore', targetId: 'pier', workId: null,
    label: '码头', context: '出生地 · 人物小传', archived: false,
  }])
  expect(characterLoreReferences({ ...world, usages: world.usages.slice(1) })).toEqual([])
})

it('retains distinct usage instances between the same endpoints', () => {
  const usage = world.usages[0]
  const data = { ...world, usages: [usage, { ...usage, id: 'ref3', usageRole: '归乡' }] }
  expect(characterLoreReferences(data).map(r => [r.id, r.targetId, r.context])).toEqual([
    ['ref1', 'pier', '出生地 · 人物小传'], ['ref3', 'pier', '归乡 · 人物小传'],
  ])
})

it('rejects cross-project, ambiguous or decorated project identities', () => {
  const [person, work] = world.targets
  for (const targets of [[{ ...person, projectId: 'foreign' }, work], [person, person, work], [work],
    [{ ...person, workId: work.id }, work]]) {
    expect(() => characterLoreReferences({ ...world, targets })).toThrow()
  }
})
