import {
  dialogueLabels, hasSpeaker, isDialogue, settingLabels,
  type CharacterOption, type Element, type SceneDetails, type Speech,
} from './model'

function usable(value: string) {
  return typeof value === 'string' && value.trim() !== '' && !/[\p{Cc}\p{Cs}]/u.test(value)
}

// Never choose the first match when a stale or malformed roster repeats an ID.
export function characterChoices(characters: readonly CharacterOption[]) {
  const seen = new Set<string>()
  const ambiguous = new Set<string>()
  for (const { id } of characters) {
    if (seen.has(id)) ambiguous.add(id)
    seen.add(id)
  }
  const choices = characters.filter(({ id, name }) =>
    usable(id) && usable(name) && !ambiguous.has(id))
  const names = new Map<string, number>()
  for (const { name } of choices) names.set(name.trim(), (names.get(name.trim()) ?? 0) + 1)
  return choices.map(({ id, name }, i) => ({
    id, name, label: names.get(name.trim()) === 1 ? name : name + '（档案 ' + (i + 1) + '）',
  }))
}

function withSpeech(line: Element, speech: Speech): Element {
  const next: Element = { ...line, speech }
  if (!Object.keys(speech).length) delete next.speech
  return next
}

// Explicit user action only. A name from a script or exchange file is never a lookup key.
export function linkCharacter(line: Element, characters: readonly CharacterOption[], id: string | null): Element {
  if (line.readOnly || !hasSpeaker(line.kind)) return line
  const speech = { ...line.speech }
  if (id === null) {
    if (speech.characterId === undefined) return line
    delete speech.characterId
    return withSpeech(line, speech)
  }
  const character = characterChoices(characters).find(option => option.id === id)
  if (!character) return line
  const text = line.kind === 'character_cue' ? character.name : line.text
  if (id === speech.characterId && character.name === speech.characterNameSnapshot && text === line.text) return line
  return { ...line, text, speech: { ...speech, characterId: id, characterNameSnapshot: character.name } }
}

export function sceneDetail(line: Element, field: keyof SceneDetails, value: string): Element {
  if (line.readOnly || line.kind !== 'scene_heading' || (line.scene?.[field] ?? '') === value) return line
  const scene = { ...line.scene }
  if (field === 'setting') {
    if (value && !Object.hasOwn(settingLabels, value)) return line
    scene.setting = value as SceneDetails['setting']
  } else if (field === 'location' || field === 'time' || field === 'number') {
    scene[field] = value
  } else return line
  if (!value) delete scene[field]
  const next: Element = { ...line, scene }
  if (!Object.keys(scene).length) delete next.scene
  return next
}

type SpeechField = Exclude<keyof Speech, 'characterId'>
export function speechDetail(line: Element, field: SpeechField, value: string): Element {
  if (line.readOnly || !hasSpeaker(line.kind)) return line
  const cueName = line.kind === 'character_cue' && field === 'characterNameSnapshot'
  if (!cueName && !isDialogue(line.kind)) return line
  if ((line.speech?.[field] ?? '') === value && (!cueName || line.text === value)) return line
  const speech = { ...line.speech }
  if (field === 'dialogueType') {
    if (value && !Object.hasOwn(dialogueLabels, value)) return line
    speech.dialogueType = value as Speech['dialogueType']
  } else if (field === 'characterNameSnapshot' || field === 'delivery' || field === 'parenthetical') {
    speech[field] = value
  } else return line
  if (!value) delete speech[field]
  return withSpeech(cueName ? { ...line, text: value } : line, speech)
}
