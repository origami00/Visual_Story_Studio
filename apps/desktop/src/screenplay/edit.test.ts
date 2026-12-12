import { expect, it } from 'vitest'
import { editorText } from '../lineEndings'
import { edit, type Edit } from './edit'
import { kinds, type Element, type Elements, type Kind } from './model'

function row(key: string, kind: Kind = 'action', text = key): Element { return { key, kind, text } }

function run(lines: Elements, i: number, action: Edit, start = editorText(lines[i].text).length, end = start) {
  let n = 0
  const next = () => {
    while (lines.some(line => line.key === 'new' + n)) n++
    return 'new' + n++
  }
  return edit(lines, { key: lines[i].key, start, end }, action, next)
}

const enter = { type: 'enter' } as const
const backspace = { type: 'backspace' } as const
const forward = { type: 'delete' } as const
const up = { type: 'move', direction: -1 } as const
const down = { type: 'move', direction: 1 } as const
const bound = { characterId: 'actor-1', characterNameSnapshot: '贺安' }
const cue = { ...row('p', 'character_cue', '贺安'), speech: bound }
const heading = { ...row('h', 'scene_heading', '归来'), scene: { location: '渡口', number: '1A' } }

it('advances the format after each kind without modifying the original paragraph', () => {
  const expected = ['action', 'action', 'dialogue', 'action', 'dialogue', 'scene_heading', 'action', 'action']
  kinds.forEach((kind, n) => {
    const line = Object.freeze(row('a', kind, '正文'))
    const result = run(Object.freeze([line]), 0, enter)!
    expect(result.lines[0]).toBe(line)
    expect(result.lines[1].kind).toBe(expected[n])
    expect(result.lines[1].text).toBe('')
    expect(result.selection).toEqual({ key: 'new0', start: 0, end: 0 })
  })
})

it('carries an explicit speaker through standalone directions, with no guessing across scenes', () => {
  const direction = row('d', 'parenthetical', '轻声')
  expect(run([cue], 0, enter)!.lines[1].speech).toEqual(bound)
  expect(run([{ ...cue, text: '小贺' }], 0, enter)!.lines[1].speech)
    .toEqual({ ...bound, characterNameSnapshot: '小贺' })
  expect(run([cue, direction, { ...direction, key: 'e' }], 2, enter)!.lines[3].speech).toEqual(bound)
  expect(run([cue, heading, direction], 2, enter)!.lines[3].speech).toBe(undefined)
  const typed = row('t', 'character_cue', '贺安')
  expect(run([typed], 0, enter)!.lines[1].speech).toEqual({ characterNameSnapshot: '贺安' })
  expect(run([typed], 0, enter, 1, 2)!.lines[1].speech).toEqual({ characterNameSnapshot: '贺' })
})

it('keeps both halves of a dialogue independent of the host ID and retains all source keys', () => {
  const speech = Object.freeze({ ...bound, delivery: '耳语', dialogueType: 'phone' as const, parenthetical: '顿' })
  for (const kind of ['dialogue', 'voice_over', 'off_screen_dialogue'] as const) {
    const original = Object.freeze({ ...row('k', kind, '前\r\n𠮷出\r\n\r尾'), speech })
    const result = run([original], 0, enter, 4, 5)!
    expect(result.lines).toEqual([
      { ...original, key: 'new0', text: '前\r\n𠮷', sourceKeys: ['k'] },
      { ...original, key: 'new1', text: '\r\n\r尾', sourceKeys: ['k'] },
    ])
    expect(result.selection).toEqual({ key: 'new1', start: 0, end: 0 })
    const joined = run(result.lines, 1, backspace, 0)!
    expect(joined.lines).toEqual([{ ...original, key: 'new2', text: '前\r\n𠮷\r\n\r尾', sourceKeys: ['k'] }])
    expect(joined.selection).toEqual({ key: 'new2', start: 4, end: 4 })
  }
})

it('derives a second split from the saved occurrence instead of skipping back a generation', () => {
  let n = 0
  const key = () => 'part' + n++
  const cut = (lines: Elements) =>
    edit(lines, { key: lines[0].key, start: 1, end: 1 }, enter, key, id => id === lines[0].key)!
  const initial = cut([row('old', 'dialogue', '甲乙丙')])
  expect(initial.lines[1].sourceKeys).toEqual(['old'])
  const saved = cut([initial.lines[1]])
  expect(saved.lines.map(line => line.sourceKeys)).toEqual([['part1'], ['part1']])
  const joined = edit(saved.lines, saved.selection, backspace, key, id => id === 'part2')!
  expect(joined.lines[0].sourceKeys).toEqual(['part2', 'part1'])
})

it('does not promote unsaved view keys to durable sources when the host knows the saved set', () => {
  const selection = { key: 'temp', start: 1, end: 1 }
  let n = 0
  const split = (line: Element) => edit([line], selection, enter, () => 'part' + n++, () => false)!
  const draft = row('temp', 'action', '甲乙')
  expect(split(draft).lines.map(line => line.sourceKeys)).toEqual([[], []])
  expect(split({ ...draft, sourceKeys: ['persisted'] }).lines.map(line => line.sourceKeys))
    .toEqual([['persisted'], ['persisted']])
})

it('keeps the cue and resulting dialogue name in sync through a cut, retaining only explicit IDs', () => {
  const snapshot = { ...bound, characterNameSnapshot: '贺' }
  const cut = run([cue], 0, enter, 1)!
  expect(cut.lines.map(line => line.text)).toEqual(['贺', '安'])
  expect(cut.lines.map(line => line.speech)).toEqual([snapshot, snapshot])
  expect(run([cue], 0, enter, 1, 2)!.lines.map(line => line.speech)).toEqual([snapshot, snapshot])
  const remaining = run([cue], 0, enter, 0, 1)!.lines[1]
  expect(remaining.speech).toEqual({ ...bound, characterNameSnapshot: '安' })
  const unbound = { ...cue, speech: { characterNameSnapshot: '贺安' } }
  expect(run([unbound], 0, enter, 1)!.lines[1].speech).toEqual({ characterNameSnapshot: '贺' })
  expect(cue.speech.characterNameSnapshot).toBe('贺安')
})

it('distinguishes a leading blank, an actual cut, and an explicit insertion', () => {
  const before = run([heading], 0, enter, 0)!
  expect(before.lines).toEqual([row('new0', 'action', ''), heading])
  expect(before.selection.key).toBe(heading.key)
  const cut = run([heading], 0, enter, 1)!
  expect(cut.lines).toEqual([
    { ...heading, key: 'new0', text: '归', sourceKeys: ['h'] },
    { ...row('new1', 'action', '来'), sourceKeys: ['h'] },
  ])
  const inserted = run([heading], 0, { type: 'insert', kind: 'transition' }, 0, 2)!
  expect(inserted.lines).toEqual([heading, row('new0', 'transition', '')])
  expect(run([row('b', 'action', '')], 0, enter)!.lines.length).toBe(2)
})

it('refuses stale selections, partial graphemes, duplicate keys and invalid offsets', () => {
  const line = row('a', 'action', '甲𠮷👩‍💻e\u0301末')
  for (const at of [-1, 1.2, 2, 4, 5, 6, 7, 9, 50]) expect(run([line], 0, enter, at)).toBeNull()
  expect(run([line], 0, enter, 8, 1)).toBeNull()
  expect(run([line], 0, enter, 1, 5)).toBeNull()
  expect(run([line], 0, enter, 3)!.lines[1].text).toBe('👩‍💻e\u0301末')
  expect(edit([line], { key: 'old', start: 1, end: 1 }, enter, () => 'b')).toBeNull()
  for (const key of ['', 'a', 'same']) {
    expect(edit([line], { key: 'a', start: 1, end: 1 }, enter, () => key)).toBeNull()
  }
  expect(edit([line], { key: 'a', start: 0, end: 0 }, enter, () => 'retired', id => id === 'retired')).toBeNull()
})

it('cycles in both directions without dropping scene or character fields', () => {
  const cycle = { type: 'cycle', reverse: false } as const
  const reverse = { type: 'cycle', reverse: true } as const
  expect(run([heading], 0, cycle)).toBeNull()
  expect(run([heading], 0, { type: 'kind', kind: 'action' })).toBeNull()
  expect(run([cue], 0, { type: 'kind', kind: 'transition' })).toBeNull()
  expect(run([cue], 0, cycle)!.lines[0]).toEqual({ ...cue, kind: 'dialogue' })
  expect(run([cue], 0, reverse)!.lines[0]).toEqual({ ...cue, kind: 'off_screen_dialogue' })
  const start = row('x', 'scene_heading')
  expect(run([start], 0, reverse)!.lines[0].kind).toBe('off_screen_dialogue')
  const changed = run([row('b')], 0, { type: 'kind', kind: 'transition' }, 0, 1)!
  expect(changed.selection).toEqual({ key: 'b', start: 0, end: 1 })
})

it('never treats spoken words as a linked cue name, even when cycling through V.O. and O.S.', () => {
  const toCue = { type: 'kind', kind: 'character_cue' } as const
  for (const kind of ['dialogue', 'voice_over', 'off_screen_dialogue'] as const) {
    const line = row('d', kind, '再等一分钟。')
    for (const speech of [bound, { characterId: 'actor-1' }, { characterNameSnapshot: '贺安' }]) {
      const spoken = { ...line, speech }
      expect(run([spoken], 0, toCue)).toBeNull()
      for (const reverse of [true, false]) {
        const changed = run([spoken], 0, { type: 'cycle', reverse })!.lines[0]
        expect(changed.kind === 'character_cue').toBe(false)
        expect(changed.text).toBe(spoken.text)
        expect(changed.speech).toEqual(speech)
      }
    }
    expect(run([line], 0, toCue)!.lines[0]).toEqual({ ...line, kind: 'character_cue' })
  }
  const blank = { ...row('d', 'dialogue', ''), speech: bound }
  const toName = run([blank], 0, { type: 'cycle', reverse: true })!
  expect(toName.lines[0]).toEqual({ ...blank, kind: 'character_cue' })
  expect(run(toName.lines, 0, { type: 'cycle', reverse: false })!.lines[0]).toEqual(blank)
})

it('does not propagate a stale actor from an anonymous speech through a direction or explicit insertion', () => {
  const hidden = { ...row('d', 'voice_over', '远处传来一个声音'), speech: { ...bound, dialogueType: 'anonymous' as const } }
  expect(run([cue, hidden, row('m', 'parenthetical')], 2, enter)!.lines[3].speech).toBe(undefined)
  expect(run([hidden], 0, { type: 'insert', kind: 'off_screen_dialogue' })!.lines[1].speech).toBe(undefined)
  expect(hidden.speech.characterId).toBe('actor-1')
})

it('leaves native character deletion alone and joins only compatible paragraph boundaries', () => {
  const a = { ...row('a', 'action', '甲\r'), sourceKeys: ['x', 'y'] }
  const b = { ...row('b', 'action', '\n乙'), sourceKeys: ['y', 'z'] }
  const joined = run([a, b], 0, forward)!
  expect(joined).toEqual(run([a, b], 1, backspace, 0))
  expect(joined.lines).toEqual([{ ...row('new0', 'action', '甲\r\n\n乙'), sourceKeys: ['x', 'y', 'z'] }])
  expect(joined.selection.start).toBe(2)
  expect(run([a, b], 0, forward, 1)).toBeNull()
  expect(run([a, b], 1, backspace, 0, 1)).toBeNull()
  expect(run([a, b], 0, backspace, 0)).toBeNull()
  expect(run([a, b], 1, forward)).toBeNull()
  expect(run([a, heading], 0, forward)).toBeNull()
  expect(run([row('u', 'action', 'e'), row('v', 'action', '\u0301')], 0, forward)).toBeNull()
  const first = { ...row('f', 'dialogue'), speech: bound }
  for (const speech of [{ ...bound, characterId: 'actor-2' }, { ...bound, delivery: '轻声' }]) {
    expect(run([first, { ...row('g', 'dialogue'), speech }], 0, forward)).toBeNull()
  }
})

it('removes ordinary empty boundaries, protecting populated metadata, scene bodies and the last paragraph', () => {
  const blank = row('b', 'action', '')
  expect(run([cue, blank], 1, backspace, 0)!.lines).toEqual([cue])
  expect(run([blank, cue], 0, forward)!.lines).toEqual([cue])
  expect(run([row('x'), { ...cue, text: '' }], 0, forward)).toBeNull()
  expect(run([heading, cue], 0, { type: 'remove' })).toBeNull()
  expect(run([cue], 0, { type: 'remove' })).toBeNull()
  expect(run([cue, blank], 1, { type: 'remove' })!.selection).toEqual({ key: 'p', start: 2, end: 2 })
})

it('moves complete scenes as units, leaving the preamble and explicit scene numbers intact', () => {
  const pre = row('pre')
  const h2 = row('h2', 'scene_heading')
  const action = row('a')
  const text = row('t', 'dialogue')
  const lines = Object.freeze([pre, heading, cue, text, h2, action])
  const swapped = [pre, h2, action, heading, cue, text]
  expect(run(lines, 1, down)!.lines).toEqual(swapped)
  expect(run(lines, 4, up)!.lines).toEqual(swapped)
  expect(run(lines, 1, up)).toBeNull()
  expect(run(lines, 4, down)).toBeNull()
  expect(run(lines, 3, down)).toBeNull()
  expect(run(lines, 2, up)).toBeNull()
  expect(run(lines, 2, down)!.lines).toEqual([pre, heading, text, cue, h2, action])
})

it('never mutates or reorders through a read-only occurrence', () => {
  const locked = { ...row('l'), readOnly: true }
  const a = row('a')
  const lines = [heading, a, locked, row('s', 'scene_heading')]
  const edits: Edit[] = [enter, backspace, forward, up, down, { type: 'remove' }, { type: 'insert', kind: 'action' },
    { type: 'kind', kind: 'dialogue' }, { type: 'cycle', reverse: true }]
  for (const action of edits) expect(run(lines, 2, action, 0)).toBeNull()
  expect(run(lines, 0, down)).toBeNull()
  expect(run(lines, 3, up)).toBeNull()
  expect(run(lines, 1, down)).toBeNull()
  expect(run(lines, 1, forward)).toBeNull()
})
