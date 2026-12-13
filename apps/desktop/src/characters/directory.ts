import {
  type Character, type CharacterData, type CharacterFields, type CharacterLocation,
  type Profile, type Reference, type ReferenceType, type Relation, type RelationFields,
  type Scoped, type Trait, type WorkFields, type WorkLink, profileLabels, referenceLabels,
} from './types'

export const traits = Object.keys(profileLabels) as Trait[]
export const pair = (first: string, second: string) => JSON.stringify([first, second])

export class CharacterError extends Error {}
export function requireValue(condition: unknown, reason: string): asserts condition {
  if (!condition) throw new CharacterError(reason)
}
export function strings(...values: unknown[]) {
  return values.every(value => typeof value === 'string' && !/[\0\p{Cs}]/u.test(value))
}
export function named(value: unknown): value is string {
  return typeof value === 'string' && value.trim().length > 0 && !/[\p{Cc}\p{Cs}]/u.test(value)
}
function validProfile(value: Profile) {
  return value && typeof value === 'object' && !Array.isArray(value) &&
    Object.entries(value).every(([field, text]) => Object.hasOwn(profileLabels, field) && strings(text))
}
export function checkProfile(f: CharacterFields) {
  requireValue(named(f.name) && named(f.characterType), '请填写人物姓名和人物类型。')
  requireValue(strings(f.description) && validProfile(f.profile), '人物资料中包含无效字段。')
  requireValue(Array.isArray(f.aliases) && f.aliases.every(named) &&
    new Set(f.aliases.map(a => a.trim())).size === f.aliases.length, '别名请每行填写一个，避免空值和重复。')
}
export function checkWorkFields(f: WorkFields) {
  requireValue(named(f.usageRole) && (f.displayName === null || named(f.displayName)) &&
    strings(f.roleDescription) && validProfile(f.localProfile), '请核对作品称谓、角色功能和本作设定。')
}
export function checkRelation(f: RelationFields) {
  requireValue(named(f.relationType) && strings(f.description), '请填写关系类型并核对说明。')
  requireValue(f.sourceCharacterId !== f.targetCharacterId, '请选择另一位人物。')
}
function rows<T extends Scoped>(list: readonly T[], projectId: string) {
  const index = new Map<string, T>()
  requireValue(Array.isArray(list), '人物投影缺少必要的列表。')
  for (const row of list) {
    requireValue(row && row.projectId === projectId && named(row.id) && !index.has(row.id),
      '人物投影包含跨项目、重复或无效的记录。')
    index.set(row.id, row)
  }
  return index
}

export function directory(data: CharacterData) {
  const scope = data.projectId
  requireValue(named(scope) && named(data.snapshot), '未确认项目和数据版本。')
  const people = rows(data.characters, scope)
  const works = rows(data.works, scope)
  const links = rows(data.links, scope)
  const relations = rows(data.relations, scope)
  const events = rows(data.events, scope)
  const refs = rows(data.references, scope)
  const changes = rows(data.changes, scope)
  const byWork = new Map<string, WorkLink>()
  for (const ch of people.values()) {
    checkProfile(ch)
    requireValue(Number.isSafeInteger(ch.revision) && ch.revision >= 0 && typeof ch.archived === 'boolean',
      '人物修订或归档状态无效。')
  }
  for (const row of [...works.values(), ...events.values()]) {
    requireValue(named(row.title) && typeof row.archived === 'boolean', '作品或事件的名称、状态无效。')
  }
  for (const link of links.values()) {
    const key = pair(link.characterId, link.workId)
    checkWorkFields(link)
    requireValue(people.has(link.characterId) && works.has(link.workId) && typeof link.active === 'boolean' &&
      !byWork.has(key), '人物与作品的关联缺失或重复。')
    byWork.set(key, link)
  }
  for (const edge of relations.values()) {
    checkRelation(edge)
    requireValue(people.has(edge.sourceCharacterId) && people.has(edge.targetCharacterId) &&
      (edge.validFromEventId === null || events.has(edge.validFromEventId)) &&
      (edge.validToEventId === null || events.has(edge.validToEventId)) &&
      typeof edge.ended === 'boolean', '关系端点或有效期事件不属于当前项目。')
  }
  for (const trace of changes.values()) {
    requireValue(people.has(trace.characterId) && events.has(trace.eventId) && named(trace.stateId) &&
      named(trace.stateName) && strings(trace.before, trace.after, trace.description, trace.context),
    '人物状态必须对应当前项目的人物及事件。')
  }
  for (const ref of refs.values()) {
    requireValue(people.has(ref.characterId) && named(ref.type) && Object.hasOwn(referenceLabels, ref.type) &&
      named(ref.targetId) && named(ref.label) && strings(ref.context) && typeof ref.archived === 'boolean' &&
      (ref.workId === null || works.has(ref.workId)) &&
      (!['storyNode', 'chapter', 'document', 'block'].includes(ref.type) || ref.workId !== null) &&
      (ref.type !== 'event' || events.has(ref.targetId)), '引用缺失、类型未知或所属作品无效。')
  }
  const counts = new Map<string, number>()
  for (const ch of people.values()) counts.set(fold(ch.name), (counts.get(fold(ch.name)) ?? 0) + 1)
  const captions = new Map(data.characters.map((ch, i) => [
    ch.id, counts.get(fold(ch.name)) === 1 ? ch.name : ch.name + ' · ' + (i + 1),
  ]))
  return { data, people, works, links, byWork, events, relations, refs, changes, captions }
}
export type Directory = ReturnType<typeof directory>

export function workLink(book: Directory, characterId: string, workId: string | null) {
  return workId === null ? undefined : book.byWork.get(pair(characterId, workId))
}
export function localName(person: Character, link?: WorkLink) {
  return link?.active && link.characterId === person.id && link.projectId === person.projectId
    ? link.displayName || person.name : person.name
}
export function effectiveProfile(person: Character, link?: WorkLink): Profile {
  if (!link?.active || link.characterId !== person.id || link.projectId !== person.projectId) return person.profile
  return { ...person.profile, ...link.localProfile }
}

function fold(text: string) { return text.normalize('NFKC').toLowerCase().trim() }
export function searchCharacters(book: Directory, search: string, workId: string | null, archived = false) {
  const query = fold(search)
  const matched: Character[] = []
  for (const person of book.people.values()) {
    if (person.archived !== archived) continue
    const link = workLink(book, person.id, workId)
    if (workId !== null && (!link?.active || book.works.get(workId)?.archived)) continue
    if (!query || [person.name, person.characterType, ...person.aliases,
      link?.displayName ?? '', link?.usageRole ?? '', effectiveProfile(person, link).identity ?? '']
      .some(value => fold(value).includes(query))) matched.push(person)
  }
  return matched
}

// Compatible with screenplay.CharacterOption. Missing links never imply a cast.
export function screenplayCast(data: CharacterData, projectId: string, workId: string) {
  const book = directory(data)
  requireValue(projectId === data.projectId && book.works.has(workId) && !book.works.get(workId)!.archived,
    '请选择本项目中有效的作品。')
  return searchCharacters(book, '', workId).map(person =>
    ({ id: person.id, name: localName(person, workLink(book, person.id, workId)) }))
}

// Canonical identities for WorldbookData.targets, never alternate copies per work.
export function worldbookCharacters(data: CharacterData) {
  return searchCharacters(directory(data), '', null).map(person => ({
    type: 'character' as const, id: person.id, projectId: person.projectId, name: person.name,
    workId: null, worldId: null,
  }))
}

export function adjacent(book: Directory, characterId: string, includeEnded: boolean) {
  const edges: Relation[] = []
  for (const edge of book.relations.values()) {
    if (!includeEnded && edge.ended) continue
    if (edge.sourceCharacterId === characterId || edge.targetCharacterId === characterId) edges.push(edge)
  }
  return edges
}
export function otherEnd(edge: Relation, id: string) {
  return edge.sourceCharacterId === id ? edge.targetCharacterId : edge.sourceCharacterId
}
export function available(book: Directory, ref: Reference) {
  return !ref.archived && !book.people.get(ref.characterId)?.archived &&
    (ref.workId === null || (!book.works.get(ref.workId)?.archived && !!workLink(book, ref.characterId, ref.workId)?.active)) &&
    (ref.type !== 'event' || !book.events.get(ref.targetId)?.archived)
}
export function locate(book: Directory, characterId: string, referenceId: string): CharacterLocation {
  const ref = book.refs.get(referenceId)
  requireValue(ref && ref.characterId === characterId && available(book, ref), '此引用不可定位，请刷新项目后重试。')
  const { projectId, snapshot } = book.data
  return { projectId, snapshot, characterId, referenceId, type: ref.type, targetId: ref.targetId, workId: ref.workId }
}
export function charactersFor(data: CharacterData, target: {
  projectId: string; type: ReferenceType; id: string; workId: string | null
}) {
  const book = directory(data)
  requireValue(target.projectId === data.projectId, '关联内容不属于当前项目。')
  const hits = new Set<string>()
  for (const ref of book.refs.values()) {
    if (ref.type === target.type && ref.targetId === target.id && ref.workId === target.workId && available(book, ref))
      hits.add(ref.characterId)
  }
  return Array.from(hits)
}
