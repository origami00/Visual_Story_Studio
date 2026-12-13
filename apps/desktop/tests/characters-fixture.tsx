// Only bundled in memory by characters-flow.mjs. No browser storage or IPC.
import { createRoot } from 'react-dom/client'
import { useState } from 'react'
import '../src/studio.css'
import {
  CharacterWorkspace, screenplayCast, worldbookCharacters,
  type Character, type CharacterCommand, type CharacterData, type CharacterLocation, type CharacterReceipt,
} from '../src/characters'

const projectId = 'harbor'
const key = (id: string) => ({ id, projectId })
function character(id: string, name: string, characterType: string, description: string): Character {
  return { ...key(id), name, characterType, description, aliases: [], profile: {}, archived: false, revision: 4 }
}
let model: CharacterData = {
  projectId, snapshot: 'r1',
  characters: [
    { ...character('c1', '陆沉舟', '领航员', '从旧港开往灯塔的末班船上，唯一认得暗礁水道的领航员。'),
      aliases: ['阿舟', '老码头'], profile: { identity: '南港夜航领航员', appearance: '左眉有一道很浅的旧疤',
        costume: '褪色的蓝色雨衣，袖口缝了两道反光条', habits: '上船前把表拨快四分钟',
        personality: '少言，记得每个人上一次靠岸的日子', motive: '父亲失踪的那晚，灯塔没有亮。',
        goal: '找回标着旧航线的日志', background: '在修船厂长大，十六岁第一次独自驶过南湾。',
        ability: '能从潮声分辨暗礁距离', limit: '右耳听力受损' } },
    character('c2', '林遥', '邮差', '替岛上居民送信。'), character('c3', '陆沉舟', '档案员', '同名的港务局档案员。'),
    character('c4', '虞灯', '修理师', ''), character('c5', '周湛', '船长', ''),
    { ...character('old', '老顾', '水手', ''), archived: true },
  ],
  works: [
    { ...key('novel'), title: '潮痕 · 长篇', archived: false },
    { ...key('film'), title: '末班渡轮 · 剧本', archived: false },
    { ...key('closed'), title: '存档', archived: true },
  ],
  links: [['c1', 'novel', '沉舟'], ['c2', 'film', '阿遥'], ['c3', 'film', '档案员']].map(([characterId, workId, displayName], i) => ({
    ...key('link' + i), characterId, workId, displayName, active: true, usageRole: '主要人物',
    roleDescription: '', localProfile: {},
  })),
  relations: [
    ['c1','c2','同船搭档'], ['c3','c1','来信人'], ['c1','c4','雇主'], ['c5','c1','师徒'], ['c2','c1','委托人'],
  ].map(([sourceCharacterId, targetCharacterId, relationType], i) => ({
    ...key('edge' + i), sourceCharacterId, targetCharacterId, relationType, description: '',
    validFromEventId: 'fog', validToEventId: null, ended: false,
  })),
  events: [{ ...key('fog'), title: '封港', archived: false }, { ...key('clear'), title: '雾散', archived: false }],
  references: [
    { ...key('link-n'), type: 'chapter', targetId: 'n1', characterId: 'c1', workId: 'novel',
      label: '第一章　港灯', context: '首次登船', archived: false },
    { ...key('link-w'), type: 'lore', targetId: 'w1', characterId: 'c1', workId: null,
      label: '引航公会', context: '南港分会成员', archived: false },
    { ...key('link-c'), type: 'asset', targetId: 'map', characterId: 'c1', workId: null,
      label: '旧航图', context: '已归档', archived: true },
  ],
  changes: [{ ...key('state01'), characterId: 'c1', eventId: 'fog', stateId: 'duty', stateName: '值守情况',
    before: '岸上待命', after: '出航', description: '被临时召回', context: '南港 · 主时间线' }],
}

let seq = 1
const log: CharacterCommand[] = []
const ack = new Map<string, { command: CharacterCommand; receipt: CharacterReceipt }>()
const locations: CharacterLocation[] = []
let mode: 'normal' | 'lost' | 'before' | 'after' | 'invalid' | 'busy' = 'normal'
let resume: (() => void) | undefined
let refresh: (next: CharacterData) => void
let protectedDraft = false
const rendezvous = () => new Promise<void>(done => { resume = done })
function apply(command: CharacterCommand): CharacterReceipt {
  if (command.projectId !== model.projectId || command.expectedSnapshot !== model.snapshot ||
    !command.commandId || command.revisions.some(a => !model.characters.some(c => c.id === a.characterId && c.revision === a.revision)))
    throw Error('REVISION_CONFLICT')
  const next = structuredClone(model)
  const id = 'fixture-' + (++seq)
  const e = command.edit
  let recordId = id
  switch (e.kind) {
    case 'saveCharacter':
      if (e.characterId) {
        recordId = e.characterId
        next.characters = model.characters.map(c => c.id === e.characterId ? { ...c, ...e.fields, revision: c.revision + 1 } : c)
      } else next.characters = [...model.characters, { ...key(id), ...e.fields, archived: false, revision: 1 }]
      break
    case 'assignWork': {
      const current = model.links.find(l => l.characterId === e.characterId && l.workId === e.workId)
      recordId = current?.id ?? id
      const assigned = { ...key(recordId), characterId: e.characterId, workId: e.workId, ...e.fields, active: true }
      next.links = current ? model.links.map(l => l.id === current.id ? assigned : l) : [...model.links, assigned]
      break
    }
    case 'leaveWork':
      recordId = e.linkId
      next.links = model.links.map(l => l.id === e.linkId ? { ...l, active: false } : l)
      break
    case 'addRelation':
      next.relations = [...model.relations, { ...key(id), ...e.fields, ended: false, validToEventId: null }]
      break
    case 'endRelation':
      recordId = e.relationId
      next.relations = model.relations.map(r => r.id === e.relationId ? { ...r, validToEventId: e.validToEventId, ended: true } : r)
      break
  }
  next.snapshot = 'r' + seq
  const receipt = { projectId, commandId: command.commandId, recordId, previousSnapshot: model.snapshot, snapshot: next.snapshot }
  model = next
  ack.set(command.commandId, { command: structuredClone(command), receipt })
  return receipt
}

async function commit(command: CharacterCommand) {
  log.push(structuredClone(command))
  const previous = ack.get(command.commandId)
  if (previous && JSON.stringify(previous.command) !== JSON.stringify(command)) throw Error('IDEMPOTENCY_KEY_REUSED')
  const behavior = mode
  mode = 'normal'
  if (behavior === 'busy') throw Error('PROJECT_BUSY')
  const receipt = previous?.receipt ?? apply(command)
  const issued = model
  if (behavior === 'after') resume = () => refresh(issued)
  else refresh(issued)
  if (behavior === 'before') await rendezvous()
  if (behavior === 'lost') throw Error('MIGRATION_COMMIT_UNKNOWN')
  return behavior === 'invalid' ? { ...receipt, projectId: 'other' } : receipt
}

function Fixture() {
  const [data, update] = useState(model)
  const [, report] = useState(false)
  refresh = update
  return <CharacterWorkspace data={data} onCommit={commit} onInspect={location => locations.push(location)}
    onProtectedChange={flag => { protectedDraft = flag; report(flag) }}/>
}
if (location.origin !== 'http://127.0.0.1:5178' || location.pathname !== '/characters-test') throw Error('Synthetic test only')
Object.assign(window, {
  castTest: {
    scenario: (value: typeof mode) => { mode = value },
    resume: () => { resume?.(); resume = undefined },
    switch: () => refresh({ ...model, projectId: 'switched', snapshot: 'another',
      characters: [], works: [], links: [], relations: [], references: [], events: [], changes: [] }),
    restore: () => refresh(model),
    state: () => structuredClone({ model, log, saved: ack.size, locations, protectedDraft,
      cast: screenplayCast(model, projectId, 'film'), targets: worldbookCharacters(model) }),
  },
})
createRoot(document.getElementById('root')!).render(<Fixture/>)
