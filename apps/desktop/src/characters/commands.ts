import {
  CharacterError, checkProfile, checkRelation, checkWorkFields, named, requireValue, traits, workLink,
  type Directory,
} from './directory'
import type {
  CharacterCommand, CharacterEdit, CharacterFields, CharacterReceipt, Profile, RelationFields, WorkFields,
} from './types'

export function canonicalFields(fields: CharacterFields): CharacterFields {
  const { name, characterType, description, aliases, profile } = fields
  return { name, characterType, description, aliases: [...aliases], profile: { ...profile } }
}
export function localFields(fields: WorkFields): WorkFields {
  const { displayName, usageRole, roleDescription, localProfile } = fields
  return { displayName, usageRole, roleDescription, localProfile: { ...localProfile } }
}

// Reconstruct the message from allowed fields. In particular, a form cannot
// submit a second project identity, arbitrary metadata or placement history.
export function makeCommand(book: Directory, edit: CharacterEdit, commandId: string): CharacterCommand {
  requireValue(named(commandId), '缺少命令标识。')
  const revisions: CharacterCommand['revisions'][number][] = []
  const base = { projectId: book.data.projectId, expectedSnapshot: book.data.snapshot, commandId, revisions }
  function person(id: string) {
    const row = book.people.get(id)
    requireValue(row && !row.archived, '人物已归档或不属于当前项目。')
    revisions.push({ characterId: row.id, revision: row.revision })
  }
  function activeWork(id: string) {
    const work = book.works.get(id)
    requireValue(work && !work.archived, '请选择本项目中有效的作品。')
  }
  function event(id: string) {
    const row = book.events.get(id)
    requireValue(row && !row.archived, '请选择本项目有效的事件。')
  }
  const { kind } = edit
  switch (kind) {
    case 'saveCharacter':
      if (edit.characterId !== null) person(edit.characterId)
      checkProfile(edit.fields)
      return { ...base, edit: { kind, characterId: edit.characterId, fields: canonicalFields(edit.fields) } }
    case 'assignWork':
      person(edit.characterId)
      activeWork(edit.workId)
      checkWorkFields(edit.fields)
      return { ...base, edit: { kind, characterId: edit.characterId, workId: edit.workId, fields: localFields(edit.fields) } }
    case 'leaveWork': {
      const link = book.links.get(edit.linkId)
      person(edit.characterId)
      requireValue(link && link.characterId === edit.characterId && link.active, '当前作品关联已失效。')
      activeWork(link.workId)
      return { ...base, edit: { kind, characterId: edit.characterId, linkId: link.id } }
    }
    case 'addRelation': {
      const { sourceCharacterId, targetCharacterId, relationType, description, validFromEventId } = edit.fields
      checkRelation(edit.fields)
      person(sourceCharacterId)
      person(targetCharacterId)
      if (validFromEventId !== null) event(validFromEventId)
      return { ...base, edit: { kind, fields: {
        sourceCharacterId, targetCharacterId, relationType, description, validFromEventId,
      } } }
    }
    case 'endRelation': {
      const row = book.relations.get(edit.relationId)
      requireValue(row && !row.ended && row.validToEventId === null, '这条关系已经结束或已有结束事件。')
      person(row.sourceCharacterId)
      person(row.targetCharacterId)
      event(edit.validToEventId)
      requireValue(row.validFromEventId !== edit.validToEventId, '结束事件必须与起始事件不同。')
      return { ...base, edit: { kind, relationId: row.id, validToEventId: edit.validToEventId } }
    }
    default: throw new CharacterError('无法识别的人物操作。')
  }
}

export function checkReceipt(before: Directory, request: CharacterCommand, ack: CharacterReceipt) {
  const edit = request.edit
  requireValue(ack && ack.projectId === request.projectId && ack.commandId === request.commandId &&
    ack.previousSnapshot === request.expectedSnapshot && before.data.projectId === ack.projectId &&
    before.data.snapshot === ack.previousSnapshot && named(ack.snapshot) &&
    ack.snapshot !== ack.previousSnapshot && named(ack.recordId), '回执身份或版本不一致，请保留输入。')
  const id = ack.recordId
  let correct: boolean
  switch (edit.kind) {
    case 'saveCharacter':
      correct = edit.characterId === null ? !before.people.has(id) : edit.characterId === id
      break
    case 'assignWork': {
      const existing = workLink(before, edit.characterId, edit.workId)
      correct = existing ? existing.id === id : !before.links.has(id)
      break
    }
    case 'leaveWork': correct = edit.linkId === id; break
    case 'addRelation': correct = !before.relations.has(id); break
    case 'endRelation': correct = edit.relationId === id; break
  }
  requireValue(correct, '回执对应的记录不正确，请保留输入。')
}

function sameProfile(a: Profile, b: Profile) {
  return traits.every(field => a[field] === b[field])
}
function samePerson(a: CharacterFields, b: CharacterFields) {
  return a.name === b.name && a.characterType === b.characterType && a.description === b.description &&
    a.aliases.length === b.aliases.length && a.aliases.every((alias, i) => alias === b.aliases[i]) && sameProfile(a.profile, b.profile)
}
function sameWork(a: WorkFields, b: WorkFields) {
  return a.displayName === b.displayName && a.usageRole === b.usageRole && a.roleDescription === b.roleDescription &&
    sameProfile(a.localProfile, b.localProfile)
}
function sameRelation(a: RelationFields, b: RelationFields) {
  return a.sourceCharacterId === b.sourceCharacterId && a.targetCharacterId === b.targetCharacterId &&
    a.relationType === b.relationType && a.description === b.description && a.validFromEventId === b.validFromEventId
}

// A reply can arrive before or after React receives the new projection.
// Only the matching, visibly applied version may release the edit buffer.
export function confirmedCharacter(before: Directory, request: CharacterCommand,
  ack: CharacterReceipt, current: Directory): string {
  checkReceipt(before, request, ack)
  requireValue(current.data.projectId === ack.projectId && current.data.snapshot === ack.snapshot,
    '新快照与保存结果不一致。')
  const id = ack.recordId
  const edit = request.edit
  const missing = '尚未在新快照中确认这次修改，已保留输入。'
  switch (edit.kind) {
    case 'saveCharacter': {
      const next = current.people.get(id)
      const old = before.people.get(id)
      requireValue(next && !next.archived && (!old || next.revision > old.revision) && samePerson(next, edit.fields), missing)
      return next.id
    }
    case 'assignWork':
    case 'leaveWork': {
      const next = current.links.get(id)
      const link = before.links.get(id)
      const old = before.people.get(edit.characterId)
      const ch = current.people.get(edit.characterId)
      requireValue(next && old && ch && samePerson(old, ch) && next.characterId === edit.characterId, missing)
      if (edit.kind === 'assignWork')
        requireValue(next.active && next.workId === edit.workId && sameWork(next, edit.fields), missing)
      else requireValue(link && !next.active && next.workId === link.workId && sameWork(link, next), missing)
      return next.characterId
    }
    case 'addRelation': {
      const next = current.relations.get(id)
      requireValue(next && !next.ended && next.validToEventId === null && sameRelation(next, edit.fields), missing)
      return next.sourceCharacterId
    }
    case 'endRelation': {
      const old = before.relations.get(id)
      const next = current.relations.get(id)
      requireValue(old && next && next.ended && sameRelation(old, next) &&
        next.validToEventId === edit.validToEventId, missing)
      return next.sourceCharacterId
    }
  }
}
