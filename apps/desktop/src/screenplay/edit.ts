import { editorText } from '../lineEndings'
import { hasSpeaker, isDialogue, kinds, speakerText } from './model'
import type { Element, Elements, Kind, NewKey, Speech } from './model'

export interface Selection { key: string; start: number; end: number }
export type Edit =
  | { type: 'enter' }
  | { type: 'insert'; kind: Kind }
  | { type: 'cycle'; reverse: boolean }
  | { type: 'kind'; kind: Kind }
  | { type: 'remove' }
  | { type: 'backspace' }
  | { type: 'delete' }
  | { type: 'move'; direction: -1 | 1 }

const nextKind: Record<Kind, Kind> = {
  scene_heading: 'action', action: 'action', character_cue: 'dialogue',
  dialogue: 'action', parenthetical: 'dialogue', transition: 'scene_heading',
  voice_over: 'action', off_screen_dialogue: 'action',
}

const graphemes = new Intl.Segmenter('zh', { granularity: 'grapheme' })
function boundary(text: string, at: number) {
  return at === 0 || at === text.length || graphemes.segment(text).containing(at)?.index === at
}

// Mapping a DOM cut by matching the visible prefix/suffix is ambiguous when
// adjacent blank lines have different EOLs. Count each CRLF exactly once.
function rawOffset(raw: string, at: number) {
  if (!raw.includes('\r')) return at
  let i = 0
  for (let n = 0; n < at; n++) i += raw[i] === '\r' && raw[i + 1] === '\n' ? 2 : 1
  return i
}

function caret(key: string, at = 0): Selection { return { key, start: at, end: at } }
function origins(line: Element, knownSource?: (key: string) => boolean) {
  // Once this occurrence has been saved, a subsequent split derives from it,
  // not directly from its ancestors. Never invent persistent IDs for new rows.
  if (!knownSource) return line.sourceKeys ?? [line.key]
  return knownSource(line.key) ? [line.key] : line.sourceKeys ?? []
}

function withText(line: Element, text: string): Element {
  if (text === line.text) return line
  const { speech } = line
  if (line.kind === 'character_cue' && speech &&
      (speech.characterId || speech.characterNameSnapshot !== undefined)) {
    return { ...line, text, speech: { ...speech, characterNameSnapshot: text } }
  }
  return { ...line, text }
}

function populated(fields?: object) {
  return !!fields && Object.values(fields).some(value => value !== undefined && value !== '')
}

function retype(line: Element, kind: Kind): Element | null {
  if (!kinds.includes(kind) || line.kind === kind) return null
  if (populated(line.scene) || (populated(line.speech) && !hasSpeaker(kind))) return null
  // A cue's text is its editable name. Adopting the profile name on a cue
  // must never replace spoken words that already have a separate speaker.
  if (kind === 'character_cue' && isDialogue(line.kind) && line.text &&
      (line.speech?.characterId || line.speech?.characterNameSnapshot)) return null
  const { scene: _scene, speech, ...rest } = line
  return hasSpeaker(kind) && speech ? { ...rest, kind, speech } : { ...rest, kind }
}

// A new speech after a cue or a standalone direction inherits a speaker, never
// an instruction, a guessed character ID, or an earlier scene's last speaker.
function speaker(lines: Elements, i: number): Speech | undefined {
  while (i >= 0 && lines[i].kind === 'parenthetical') i--
  const source = lines[i]
  if (!source || !hasSpeaker(source.kind) || source.speech?.dialogueType === 'anonymous') return
  const characterId = source.speech?.characterId
  const name = speakerText(source)
  if (!characterId && !name) return
  return { ...(characterId && { characterId }), ...(name && { characterNameSnapshot: name }) }
}

function mergeable(left: Element, right: Element) {
  if (left.kind !== right.kind || left.kind === 'scene_heading' || left.kind === 'character_cue') return false
  if (populated(left.scene) || populated(right.scene)) return false
  const a: Speech = left.speech ?? {}
  const b: Speech = right.speech ?? {}
  const keys = Object.keys({ ...a, ...b }) as (keyof Speech)[]
  return keys.every(key => a[key] === b[key])
}

function move(lines: Elements, i: number, direction: -1 | 1): Elements | null {
  const heading = (n: number) => lines[n].kind === 'scene_heading'
  let start = i, middle = i + 1, end = i + 1
  if (heading(i)) {
    // Moving a heading carries its body. A preamble is not a neighboring scene.
    while (middle < lines.length && !heading(middle)) middle++
    if (direction < 0) {
      end = middle
      middle = i
      do { start-- } while (start >= 0 && !heading(start))
      if (start < 0) return null
    } else {
      if (middle === lines.length) return null
      end = middle + 1
      while (end < lines.length && !heading(end)) end++
    }
  } else {
    const neighbor = i + direction
    if (!lines[neighbor] || heading(neighbor)) return null
    start = Math.min(i, neighbor)
    middle = start + 1
    end = start + 2
  }
  if (lines.slice(start, end).some(line => line.readOnly)) return null
  return [...lines.slice(0, start), ...lines.slice(middle, end), ...lines.slice(start, middle), ...lines.slice(end)]
}

// null leaves the draft untouched. Textarea editing owns ordinary Backspace /
// Delete; the caller intercepts only a collapsed caret on a paragraph boundary.
export function edit(lines: Elements, selection: Selection, action: Edit, newKey: NewKey,
  knownSource?: (key: string) => boolean):
  { lines: Elements; selection: Selection } | null {
  const i = lines.findIndex(line => line.key === selection.key)
  const line = lines[i]
  if (!line || line.readOnly) return null
  const text = editorText(line.text)
  const { start, end } = selection
  if (!Number.isInteger(start) || !Number.isInteger(end) || start < 0 || end < start || end > text.length ||
      !boundary(text, start) || !boundary(text, end)) return null

  function replace(at: number, count: number, items: Elements, focus: Selection) {
    const result = lines.slice()
    result.splice(at, count, ...items)
    return { lines: result, selection: focus }
  }
  function fresh() {
    const key = newKey()
    return key && !knownSource?.(key) && !lines.some(item => item.key === key) ? key : null
  }
  function remove(at: number) {
    if (lines.length === 1 || (lines[at].kind === 'scene_heading' && lines[at + 1] &&
        lines[at + 1].kind !== 'scene_heading')) return null
    const after = lines[at + 1]
    return replace(at, 1, [], after ? caret(after.key) : caret(lines[at - 1].key, editorText(lines[at - 1].text).length))
  }

  switch (action.type) {
    case 'kind': {
      const changed = retype(line, action.kind)
      return changed && replace(i, 1, [changed], selection)
    }
    case 'cycle': {
      const index = kinds.indexOf(line.kind)
      for (let n = 1; n < kinds.length; n++) {
        const changed = retype(line, kinds[(index + kinds.length + (action.reverse ? -n : n)) % kinds.length])
        if (changed) return replace(i, 1, [changed], selection)
      }
      return null
    }
    case 'move': {
      const moved = move(lines, i, action.direction)
      return moved && { lines: moved, selection }
    }
    case 'remove': return remove(i)
    case 'insert':
    case 'enter': {
      const key = fresh()
      if (!key) return null
      const blank = (kind: Kind, previous = line): Element => {
        const speech = isDialogue(kind)
          ? (previous.kind === 'character_cue' ? speaker([previous], 0) : speaker(lines, i))
          : undefined
        return { key, kind, text: '', ...(speech && { speech }) }
      }
      if (action.type === 'insert') {
        if (!kinds.includes(action.kind)) return null
        return replace(i + 1, 0, [blank(action.kind)], caret(key))
      }
      const before = start === text.length ? line.text : line.text.slice(0, rawOffset(line.text, start))
      const after = end === text.length ? '' : line.text.slice(rawOffset(line.text, end))
      if (!after) {
        const current = withText(line, before)
        return replace(i, 1, [current, blank(nextKind[line.kind], current)], caret(key))
      }
      if (!before) {
        return replace(i, 1, [blank('action'), withText(line, after)], caret(line.key))
      }

      // A true split retires the old occurrence. The host allocates both new
      // persistent blocks and records their original lineage on commit.
      const rightKey = fresh()
      if (!rightKey || rightKey === key) return null
      const sourceKeys = origins(line, knownSource)
      const left = { ...withText(line, before), key, sourceKeys }
      const kind = isDialogue(line.kind) ? line.kind : nextKind[line.kind]
      const right = isDialogue(line.kind)
        ? { ...line, key: rightKey, text: after, sourceKeys }
        : { ...blank(kind, left), key: rightKey, text: after, sourceKeys }
      return replace(i, 1, [left, right], caret(rightKey))
    }
    case 'backspace':
    case 'delete': {
      const backwards = action.type === 'backspace'
      if (start !== end || start !== (backwards ? 0 : text.length)) return null
      const at = backwards ? i - 1 : i
      const left = lines[at], right = lines[at + 1]
      if (!left || !right || left.readOnly || right.readOnly) return null
      const empty = (item: Element) => item.kind !== 'scene_heading' && !item.text &&
        !populated(item.speech) && !populated(item.scene)
      if (empty(left)) return replace(at, 1, [], caret(right.key))
      const offset = editorText(left.text).length
      if (empty(right)) return replace(at + 1, 1, [], caret(left.key, offset))
      if (!mergeable(left, right)) return null

      // A lone CR followed by LF must remain two visible line breaks.
      const separator = left.text.endsWith('\r') && right.text.startsWith('\n') ? '\n' : ''
      const joined = left.text + separator + right.text
      if (!boundary(editorText(joined), offset)) return null
      const key = fresh()
      if (!key) return null
      const sourceKeys = [...new Set([...origins(left, knownSource), ...origins(right, knownSource)])]
      return replace(at, 2, [{ ...left, key, text: joined, sourceKeys }], caret(key, offset))
    }
  }
}
