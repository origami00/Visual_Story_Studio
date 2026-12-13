import { expect, it } from 'vitest'
import { characterChoices, linkCharacter, sceneDetail, speechDetail } from './details'
import { speakerText, type Element } from './model'
import { proofRuns } from './proof'
import { sceneIndex } from './scenes'
import { toFountain } from './fountain'

const people = [{ id: 'one', name: '舟' }, { id: 'two', name: '舟' }, { id: 'three', name: '雪' }]
const cue: Element = { key: 'cue', kind: 'character_cue', text: '舟' }
const line: Element = {
  key: 'line', kind: 'dialogue', text: '别回来。\r\n快走！', sourceKeys: ['a', 'b'],
  speech: { delivery: '低声', parenthetical: '转身', dialogueType: 'phone' },
}
const heading: Element = { key: 'heading', kind: 'scene_heading', text: '远处的钟声' }

it('keeps the raw heading and unrelated fields while setting or clearing individual scene details', () => {
  let next = sceneDetail(heading, 'setting', 'both')
  next = sceneDetail(next, 'location', '候车室 · 东侧')
  next = sceneDetail(next, 'time', '入夜')
  next = sceneDetail(next, 'number', '7A')
  expect(next).toEqual({ ...heading, scene: { setting: 'both', location: '候车室 · 东侧', time: '入夜', number: '7A' } })
  expect(sceneDetail(next, 'time', '入夜')).toBe(next)
  expect(sceneDetail(next, 'number', '').scene).toEqual({ setting: 'both', location: '候车室 · 东侧', time: '入夜' })
  expect(sceneDetail(next, 'setting', 'toString')).toBe(next)
  expect(sceneDetail(sceneDetail(heading, 'number', '8'), 'number', '')).toEqual(heading)
  expect(heading.scene).toBeUndefined()
})

it('disambiguates equal display names without using any name as an ID', () => {
  const choices = characterChoices(people)
  expect(choices[0].label).not.toBe(choices[1].label)
  expect(choices[2].label).toBe('雪')
  expect(linkCharacter(cue, people, '舟')).toBe(cue)
  expect(speechDetail(line, 'characterNameSnapshot', '舟').speech?.characterId).toBeUndefined()
  const linked = linkCharacter(cue, people, 'two')
  expect(linked.speech).toEqual({ characterId: 'two', characterNameSnapshot: '舟' })
  expect(linkCharacter(linked, people, 'one').speech?.characterId).toBe('one')
  expect(cue.speech).toBeUndefined()
})

it('keeps a stale association and snapshot until the user explicitly changes it', () => {
  const linked = linkCharacter(cue, people, 'two')
  const renamed = [{ id: 'two', name: '舟舟' }]
  const alias = speechDetail(linked, 'characterNameSnapshot', '小舟')
  expect(alias.text).toBe('小舟')
  expect(alias.speech).toEqual({ characterId: 'two', characterNameSnapshot: '小舟' })
  expect(linkCharacter(alias, [], 'two')).toBe(alias)
  expect(linkCharacter(alias, people, 'missing')).toBe(alias)
  const refreshed = linkCharacter(alias, renamed, 'two')
  expect(refreshed.text).toBe('舟舟')
  expect(refreshed.speech?.characterNameSnapshot).toBe('舟舟')
  expect(linkCharacter(refreshed, renamed, 'two')).toBe(refreshed)
  const detached = linkCharacter(alias, [], null)
  expect(detached.speech).toEqual({ characterNameSnapshot: '小舟' })
  expect(speakerText(detached)).toBe('小舟')
  expect(linkCharacter(detached, renamed, null)).toBe(detached)
})

it('rejects unknown, empty, duplicate and malformed choices without overwriting the current speaker', () => {
  const linked = linkCharacter(line, people, 'three')
  const bad = [
    { id: '', name: '空' }, { id: ' ', name: '空格' }, { id: 'empty', name: '\u3000' },
    { id: 'x', name: '甲' }, { id: 'x', name: '乙' }, { id: 'y', name: '甲\n乙' },
    { id: 'z', name: '\ud800' }, { id: 'fake\0', name: '无效' },
  ]
  expect(characterChoices(bad)).toEqual([])
  for (const { id } of bad) expect(linkCharacter(linked, bad, id)).toBe(linked)
  expect(speechDetail(linked, 'characterId' as never, 'x')).toBe(linked)
  expect(linked.speech?.characterId).toBe('three')
})

const dialogueKinds = ['dialogue', 'voice_over', 'off_screen_dialogue'] as const
it.each(dialogueKinds)('keeps %s body and lineage unchanged when editing speech', kind => {
  const linked = linkCharacter({ ...line, kind }, people, 'three')
  let next = speechDetail(linked, 'parenthetical', '回头')
  next = speechDetail(next, 'delivery', '慢一些')
  next = speechDetail(next, 'dialogueType', 'group')
  expect(next).toEqual({
    ...line, kind,
    speech: {
      characterId: 'three', characterNameSnapshot: '雪',
      delivery: '慢一些', parenthetical: '回头', dialogueType: 'group',
    },
  })
  expect(speechDetail(next, 'dialogueType', '__proto__')).toBe(next)
  expect(speechDetail(next, 'dialogueType', '').speech).not.toHaveProperty('dialogueType')
  expect(linkCharacter(next, people, null).speech?.characterNameSnapshot).toBe('雪')
  expect(linked.speech?.delivery).toBe('低声')
  expect(linked.text).toBe(line.text)
})

it('refuses changes on read-only references and inapplicable elements', () => {
  for (const item of [cue, line, heading]) {
    const ref = { ...item, readOnly: true }
    expect(sceneDetail(ref, 'location', '桥上')).toBe(ref)
    expect(linkCharacter(ref, people, 'one')).toBe(ref)
    expect(speechDetail(ref, 'characterNameSnapshot', '记号')).toBe(ref)
  }
  expect(sceneDetail(line, 'number', '1')).toBe(line)
  expect(linkCharacter(heading, people, 'two')).toBe(heading)
  expect(speechDetail(heading, 'delivery', '轻声')).toBe(heading)
  expect(speechDetail(cue, 'dialogueType', 'group')).toBe(cue)
})

it('keeps a reversible local link out of an anonymous voice, in navigation, proof and exchange', () => {
  const linked = linkCharacter(line, people, 'three')
  const anonymous = speechDetail(linked, 'dialogueType', 'anonymous')
  expect(anonymous.speech?.characterId).toBe('three')
  expect(speakerText(anonymous)).toBe('')
  expect(sceneIndex([heading, anonymous])[0].speakers).toEqual([])
  expect(proofRuns([anonymous]).map(run => run.text)).toEqual(['无身份声音', '（低声）', '（转身）', line.text])
  expect(toFountain([anonymous]).text).not.toContain('雪')
  expect(speechDetail(anonymous, 'dialogueType', 'phone')).toEqual(linked)
})
