import { expect, it } from 'vitest'
import {
  adjacent, charactersFor, directory, effectiveProfile, locate, screenplayCast, searchCharacters,
  workLink, worldbookCharacters,
} from './directory'
import { checkReceipt, confirmedCharacter, makeCommand } from './commands'
import type { CharacterData, CharacterEdit, CharacterReceipt, RelationFields, WorkFields } from './types'

function sample(): CharacterData {
  const projectId = 'p'
  const key = (id: string) => ({ id, projectId })
  const person = (id: string, name: string) => ({ ...key(id), name, revision: 3, characterType: '人物',
    description: '渡口值班员', aliases: ['旧称' + id], profile: { costume: '雨披', goal: '等人' }, archived: false })
  return {
    projectId, snapshot: 'v1', characters: [person('a', '小雪'), person('b', '小雪'), { ...person('c', '路人'), archived: true }],
    works: [{ ...key('w'), title: '渡船', archived: false }, { ...key('z'), title: '往事', archived: false }],
    links: [
      { ...key('a-w'), characterId: 'a', workId: 'w', usageRole: '主角', roleDescription: '夜班',
        active: true, displayName: '雪姐', localProfile: { goal: '离开' } },
      { ...key('b-z'), characterId: 'b', workId: 'z', usageRole: '配角', roleDescription: '',
        active: false, displayName: null, localProfile: {} },
    ],
    events: [{ ...key('e1'), title: '渡船靠岸', archived: false }, { ...key('e2'), title: '潮退', archived: false }],
    relations: [{ ...key('r1'), sourceCharacterId: 'a', targetCharacterId: 'b', relationType: '同事',
      description: '共事', validFromEventId: 'e1', validToEventId: null, ended: false }],
    changes: [{ ...key('s1'), characterId: 'a', stateId: 's', stateName: '职务', eventId: 'e1', before: '见习',
      after: '值班', description: '接班', context: '冬' }],
    references: [{ ...key('ref'), characterId: 'a', workId: 'w', type: 'chapter', targetId: 'chapter-id',
      label: '归航', archived: false, context: '首次出场' }],
  }
}

it('projects a screenplay roster only through active links and keeps project identities unique', () => {
  const data = sample()
  expect(screenplayCast(data, 'p', 'w')).toEqual([{ id: 'a', name: '雪姐' }])
  expect(screenplayCast(data, 'p', 'z')).toEqual([])
  expect(worldbookCharacters(data)).toEqual(['a', 'b'].map(id =>
    ({ id, name: '小雪', type: 'character', projectId: 'p', workId: null, worldId: null })))
  expect(() => screenplayCast(data, 'different', 'w')).toThrow()
  expect(() => screenplayCast(data, 'p', 'unknown')).toThrow()
})

it('resolves aliases, role and local identity only within the selected work', () => {
  const data = sample()
  const book = directory(data)
  expect(searchCharacters(book, '雪姐', null)).toEqual([])
  expect(searchCharacters(book, '主角', 'w')).toEqual([data.characters[0]])
  expect(searchCharacters(book, '旧称b', null)).toEqual([data.characters[1]])
  expect(searchCharacters(book, '路人', null, true)).toEqual([data.characters[2]])
  expect(effectiveProfile(data.characters[0], workLink(book, 'a', 'w'))).toEqual({ costume: '雨披', goal: '离开' })
  expect(effectiveProfile(data.characters[1], data.links[0]).goal).toBe('等人')
  expect(data.characters[0].profile.goal).toBe('等人')
})

it('uses typed occurrence identities in both directions and retains but disables obsolete references', () => {
  const data = sample()
  const query = { type: 'chapter' as const, projectId: 'p', workId: 'w', id: 'chapter-id' }
  expect(charactersFor(data, query)).toEqual(['a'])
  expect(charactersFor(data, { ...query, type: 'document' })).toEqual([])
  expect(charactersFor(data, { ...query, workId: 'z' })).toEqual([])
  expect(() => charactersFor(data, { ...query, projectId: 'other' })).toThrow()
  expect(locate(directory(data), 'a', 'ref')).toEqual({ projectId: 'p', snapshot: 'v1', characterId: 'a',
    workId: 'w', type: 'chapter', targetId: 'chapter-id', referenceId: 'ref' })
  expect(() => locate(directory(data), 'b', 'ref')).toThrow()
  data.links = []
  expect(charactersFor(data, query)).toEqual([])
  expect(() => locate(directory(data), 'a', 'ref')).toThrow()
})

it('rejects unknown endpoints, cross-project data and duplicate work pairs even when one link has ended', () => {
  const data = sample()
  for (const collection of ['characters', 'works', 'events', 'links', 'changes', 'references', 'relations'] as const) {
    const row = data[collection][0]
    expect(() => directory({ ...data, [collection]: [...data[collection], row] })).toThrow()
    expect(() => directory({ ...data, [collection]: [{ ...row, projectId: 'q' }] })).toThrow()
  }
  for (const delta of [
    { links: [...data.links, { ...data.links[0], id: 'new', active: false }] },
    { relations: [{ ...data.relations[0], targetCharacterId: 'a' }] },
    { relations: [{ ...data.relations[0], validFromEventId: 'x' }] },
    { changes: [{ ...data.changes[0], eventId: 'x' }] },
    { references: [{ ...data.references[0], workId: null }] },
    { references: [{ ...data.references[0], type: '__proto__' as never }] },
  ]) expect(() => directory({ ...data, ...delta })).toThrow()
})

it('preserves separate directed and historical relations', () => {
  const data = sample()
  data.relations = [...data.relations, { ...data.relations[0], id: 'r2', sourceCharacterId: 'b',
    targetCharacterId: 'a', ended: true, validToEventId: 'e2' }]
  expect(adjacent(directory(data), 'a', true)).toHaveLength(2)
  expect(adjacent(directory(data), 'a', false).map(r => r.id)).toEqual(['r1'])
})

const role: WorkFields = { displayName: '小妹', usageRole: '主演', roleDescription: '', localProfile: { costume: '校服' } }
const edge: RelationFields = { sourceCharacterId: 'a', targetCharacterId: 'b',
  relationType: '朋友', validFromEventId: 'e1', description: '同学' }
const receipt = (recordId: string): CharacterReceipt =>
  ({ projectId: 'p', commandId: 'cmd', previousSnapshot: 'v1', snapshot: 'v2', recordId })

it('projects only whitelisted fields and binds the canonical revision', () => {
  const data = sample()
  const book = directory(data)
  const full = { ...data.characters[0], name: '初雪', metadata: 'preserve elsewhere' }
  const req = makeCommand(book, { kind: 'saveCharacter', characterId: 'a', fields: full }, 'cmd')
  expect(req.edit).not.toHaveProperty('fields.projectId')
  expect(req.edit).not.toHaveProperty('fields.metadata')
  expect(req.revisions).toEqual([{ characterId: 'a', revision: 3 }])
  const view = { ...data, snapshot: 'v2', characters: [{ ...full, revision: 4 }, ...data.characters.slice(1)] }
  expect(confirmedCharacter(book, req, receipt('a'), directory(view))).toBe('a')
  expect(() => confirmedCharacter(book, req, receipt('a'), directory({ ...data, snapshot: 'v2' }))).toThrow()
  const create = makeCommand(book, { kind: 'saveCharacter', characterId: null, fields: full }, 'cmd')
  expect(() => checkReceipt(book, create, receipt('b'))).toThrow()
  expect(confirmedCharacter(book, create, receipt('new'),
    directory({ ...view, characters: [...view.characters, { ...full, id: 'new' }] }))).toBe('new')
})

it('reactivates the existing work link and rejects canonical changes disguised as overrides', () => {
  const data = sample()
  const book = directory(data)
  const req = makeCommand(book, { kind: 'assignWork', characterId: 'b', workId: 'z', fields: role }, 'cmd')
  const changed = { ...data, snapshot: 'v2', links: [data.links[0], { ...data.links[1], ...role, active: true }] }
  expect(confirmedCharacter(book, req, receipt('b-z'), directory(changed))).toBe('b')
  expect(() => checkReceipt(book, req, receipt('replacement'))).toThrow()
  expect(() => confirmedCharacter(book, req, receipt('b-z'), directory({ ...changed,
    characters: [data.characters[0], { ...data.characters[1], name: '小妹' }] }))).toThrow()
  expect(screenplayCast(changed, 'p', 'z')).toEqual([{ id: 'b', name: '小妹' }])
})

it('requires an ended link to remain available after removing a work appearance', () => {
  const data = sample()
  const book = directory(data)
  const req = makeCommand(book, { kind: 'leaveWork', characterId: 'a', linkId: 'a-w' }, 'cmd')
  const view = directory({ ...data, snapshot: 'v2', links: [{ ...data.links[0], active: false }] })
  expect(confirmedCharacter(book, req, receipt('a-w'), view)).toBe('a')
  expect(() => confirmedCharacter(book, req, receipt('a-w'), directory({ ...data, snapshot: 'v2', links: [] }))).toThrow()
  expect(screenplayCast(view.data, 'p', 'w')).toEqual([])
})

it('checks two revisions, event identities and relation history without inferring chronology', () => {
  const data = sample()
  const book = directory(data)
  const add = makeCommand(book, { kind: 'addRelation', fields: edge }, 'cmd')
  expect(add.revisions).toEqual([{ characterId: 'a', revision: 3 }, { characterId: 'b', revision: 3 }])
  expect(confirmedCharacter(book, add, receipt('r2'), directory({ ...data, snapshot: 'v2',
    relations: [...data.relations, { ...data.relations[0], ...edge, id: 'r2' }] }))).toBe('a')
  const end = makeCommand(book, { kind: 'endRelation', relationId: 'r1', validToEventId: 'e2' }, 'cmd')
  const view = directory({ ...data, snapshot: 'v2', relations: [{ ...data.relations[0], ended: true, validToEventId: 'e2' }] })
  expect(confirmedCharacter(book, end, receipt('r1'), view)).toBe('a')
  expect(() => makeCommand(view, end.edit, 'again')).toThrow()
  expect(() => confirmedCharacter(book, end, receipt('r1'), directory({ ...data, snapshot: 'v2', relations: [] }))).toThrow()
})

it('refuses incomplete or foreign actions and mismatched acknowledgements', () => {
  const data = sample()
  const book = directory(data)
  const invalid: CharacterEdit[] = [
    { kind: 'saveCharacter', characterId: 'c', fields: data.characters[0] },
    { kind: 'saveCharacter', characterId: null, fields: { ...data.characters[0], aliases: ['词', '词'] } },
    { kind: 'leaveWork', characterId: 'b', linkId: 'a-w' },
    { kind: 'assignWork', characterId: 'a', workId: 'other', fields: role },
    { kind: 'addRelation', fields: { ...edge, targetCharacterId: 'a' } },
    { kind: 'addRelation', fields: { ...edge, targetCharacterId: 'c' } },
    { kind: 'addRelation', fields: { ...edge, validFromEventId: 'unknown' } },
    { kind: 'endRelation', relationId: 'r1', validToEventId: '' },
  ]
  for (const edit of invalid) expect(() => makeCommand(book, edit, 'cmd')).toThrow()
  const request = makeCommand(book, { kind: 'assignWork', characterId: 'a', workId: 'z', fields: role }, 'cmd')
  for (const invalid of [
    { projectId: 'other' }, { commandId: 'other' }, { previousSnapshot: 'other' }, { snapshot: 'v1' },
    { recordId: 'b-z' }, { recordId: '' },
  ]) expect(() => checkReceipt(book, request, { ...receipt('id'), ...invalid })).toThrow()
})
