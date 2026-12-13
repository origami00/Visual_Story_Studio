import { expect, test } from 'vitest'
import { caret, DraftHistory, typeIn, updateLine, type Frame } from './draft'
import type { Element } from './model'

const draft = (text: string): Frame => ({
  lines: [{ key: 'A', kind: 'action', text }], selection: caret('A', text.length),
})

test('composition and consecutive input have a single undo boundary; navigation and structure break it', () => {
  const h = new DraftHistory(1)
  const a = draft(''), b = draft('风'), c = draft('风铃'), d = draft('风铃响')
  h.push(a, b, 'A', 10)
  h.push(b, c, 'A', 90)
  h.separate()
  h.push(c, d, 'A', 92)
  expect(h.step(d, 'undo')).toBe(c)
  expect(h.step(c, 'undo')).toBe(a)
  expect(h.step(a, 'redo')).toBe(c)
  h.push(c, draft('风铃声'))
  expect(h.canRedo).toBe(false)
  expect(h.step(c, 'redo')).toBeUndefined()
})

test('a cursor jump, long pause or field change starts a new undo group', () => {
  const h = new DraftHistory(3)
  const a = draft('X'), b = draft('XY'), c = draft('ZXY'), d = draft('ZXYZ')
  const start = { ...b, selection: caret('A') }
  h.push(a, b, 'text', 0)
  h.push(start, c, 'text', 50)
  h.push(c, d, 'text', 1200)
  h.push(d, draft('标题'), 'field', 1201)
  expect(h.step(a, 'undo')).toBe(d)
  expect(h.step(d, 'undo')).toBe(c)
  expect(h.step(c, 'undo')).toBe(start)
})

test('metadata, mixed line endings and immutable occurrences survive typing', () => {
  const line: Element = { key: 'a', text: '舟\r\n兰\r室', kind: 'character_cue',
    speech: { characterId: 'id-1', characterNameSnapshot: '旧署名' } }
  const next = typeIn(line, '舟\n蓝\n室')
  expect(next.text).toBe('舟\r\n蓝\r室')
  expect(next.speech).toEqual({ ...line.speech, characterNameSnapshot: next.text })
  expect(line.text).toBe('舟\r\n兰\r室')
  expect(typeIn(line, '舟\n兰\n室')).toBe(line)
  const locked = { ...line, readOnly: true }
  expect(typeIn(locked, '丢失')).toBe(locked)
  const before = { lines: [locked], selection: caret(line.key) }
  expect(updateLine(before, next)).toBe(before)
  expect(updateLine(before, { ...next, key: 'absent' })).toBe(before)
})

test('a shorter cue clamps the selection, preserving surrounding references', () => {
  const before = draft('文字')
  const next = { ...before.lines[0], text: '' }
  const after = updateLine(before, next)
  expect(after.selection).toEqual(caret('A'))
  expect(before.lines[0].text).toBe('文字')
  expect(updateLine(before, { ...next, kind: 'dialogue' })).toBe(before)
})
