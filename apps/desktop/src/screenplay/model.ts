// Presentation values, never project identities or an alternate manuscript store.
// A key identifies one occurrence in this editing session, even for a reused block.
export const kinds = [
  'scene_heading', 'action', 'character_cue', 'dialogue', 'parenthetical',
  'transition', 'voice_over', 'off_screen_dialogue',
] as const
export type Kind = typeof kinds[number]
export const kindLabels: Record<Kind, string> = {
  scene_heading: '场景标题', action: '动作', character_cue: '人物',
  dialogue: '对白', parenthetical: '表演提示', transition: '转场',
  voice_over: '画外音', off_screen_dialogue: '画外对白',
}
export const dialogueLabels = {
  normal: '普通对白', voice_over: '画外音', inner: '内心独白', phone: '电话',
  broadcast: '广播', group: '群体', anonymous: '无身份声音',
} as const
export type DialogueType = keyof typeof dialogueLabels
export const settingLabels = { interior: '内景', exterior: '外景', both: '内外景' } as const
export interface SceneDetails {
  setting?: keyof typeof settingLabels
  location?: string
  time?: string
  number?: string
}
export interface Speech {
  characterId?: string
  characterNameSnapshot?: string
  delivery?: string
  parenthetical?: string
  dialogueType?: DialogueType
}
export interface Element {
  key: string
  kind: Kind
  text: string
  scene?: SceneDetails
  speech?: Speech
  // View keys supplied by the host, scoped to one projection. The native service
  // resolves split/merge provenance and allocates all durable IDs.
  sourceKeys?: readonly string[]
  readOnly?: boolean
}
export type Elements = readonly Element[]
export type NewKey = () => string
export interface CharacterOption { id: string; name: string }
export function isDialogue(kind: Kind) {
  return kind === 'dialogue' || kind === 'voice_over' || kind === 'off_screen_dialogue'
}
export function hasSpeaker(kind: Kind) {
  return isDialogue(kind) || kind === 'character_cue'
}
export function headingText(line: Element) {
  const s = line.scene
  return [s?.setting && settingLabels[s.setting], s?.location, s?.time, line.text]
    .filter(Boolean).join(' · ')
}
export function speakerText(line: Element) {
  // Switching a line to an anonymous voice does not erase the author's
  // previous link. Keep it out of the public script and scene navigation.
  if (isDialogue(line.kind) && line.speech?.dialogueType === 'anonymous') return ''
  return (line.kind === 'character_cue' && line.text) || line.speech?.characterNameSnapshot || ''
}
export function voiceSuffix(kind: Kind) {
  return kind === 'voice_over' ? ' (V.O.)' : kind === 'off_screen_dialogue' ? ' (O.S.)' : ''
}
