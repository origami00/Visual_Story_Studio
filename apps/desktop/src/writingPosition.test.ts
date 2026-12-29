import { afterEach, expect, it, vi } from 'vitest'
import type { Chapter, Work } from './native'
import { proseFonts } from './proseStyle'
import { lastWritingPosition, rememberWritingPosition, setWritingPositionEnabled, writingPositionEnabled } from './writingPosition'

const chapter: Chapter = { id: 'chapter', title: '旧灯塔', text: '灯\r\n𠮷🌙\r转身。', archived: false, updatedAt: 1 }
const work: Work = {
  id: 'work', documentId: 'document', title: '回信', revision: 4, updatedAt: 1, sectioned: true, chapters: [chapter],
}
const view = {
  start: 2, end: 6, direction: 'backward' as const, top: 64, width: 610,
  fontFamily: proseFonts.serif, fontSize: '18px', lineHeight: 34.02,
}

function storage() {
  const data = new Map<string, string>()
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, value: string) => data.set(k, value),
    removeItem: (k: string) => data.delete(k),
  })
  return data
}
afterEach(() => vi.unstubAllGlobals())

it('restores only the active UTF-16 edge in the LF view and keeps one local mark per project', () => {
  const data = storage()
  rememberWritingPosition('project', work, chapter, view, 360)
  expect(lastWritingPosition('project', work, chapter)).toEqual({
    view: { ...view, end: 2, direction: 'none' }, height: 360,
  })
  const record = [...data.values()][0]
  expect(JSON.parse(record)).toMatchObject({ caret: 2, length: 10, face: 'serif' })
  expect(record).not.toMatch(/旧灯塔|回信|𠮷|灯|转身|Noto|direction|start|end/u)
  rememberWritingPosition('project', work, chapter, { ...view, direction: 'forward' }, 340)
  expect(data.size).toBe(1)
  expect(lastWritingPosition('project', work, chapter)?.view).toMatchObject({ start: 6, end: 6 })
  expect(lastWritingPosition('project', work, { ...chapter, text: '灯\n𠮷🌙\n转身。' })?.view.start).toBe(6)
})

it('distinguishes full-width punctuation from legacy marks without storing CSS', () => {
  const data = storage()
  rememberWritingPosition('project', work, chapter, { ...view, fullPunctuation: true }, 360)
  expect(lastWritingPosition('project', work, chapter)?.view.fullPunctuation).toBe(true)
  const [[key, raw]] = data
  const legacy = JSON.parse(raw)
  delete legacy.fullPunctuation
  data.set(key, JSON.stringify(legacy))
  expect(lastWritingPosition('project', work, chapter)?.view).toMatchObject({ start: 2, top: 64 })
  expect(lastWritingPosition('project', work, chapter)?.view.fullPunctuation).toBeUndefined()
  data.set(key, JSON.stringify({ ...legacy, fullPunctuation: 'space-all' }))
  expect(lastWritingPosition('project', work, chapter)?.view.fullPunctuation).toBeUndefined()
})

it('rejects other projects, works, documents, chapters, revisions, archived or resized text', () => {
  storage()
  rememberWritingPosition('project', work, chapter, view, 360)
  expect(lastWritingPosition('other', work, chapter)).toBeUndefined()
  for (const patch of [{ id: 'other' }, { documentId: 'other' }, { revision: 5 }, { revision: 3 }])
    expect(lastWritingPosition('project', { ...work, ...patch }, chapter)).toBeUndefined()
  for (const patch of [{ id: 'other' }, { archived: true }, { text: chapter.text + '新' }])
    expect(lastWritingPosition('project', work, { ...chapter, ...patch })).toBeUndefined()
})

it('does not inject local CSS, split a surrogate pair, or restore malformed coordinates', () => {
  const data = storage()
  rememberWritingPosition('project', work, chapter, view, 360)
  const [[key, raw]] = data
  for (const patch of [
    { caret: 3 }, { caret: 5 }, { caret: -1 }, { caret: 11 }, { caret: 2.5 }, { caret: '2' },
    { top: -1 }, { top: '1' }, { top: 1e18 }, { width: 0 }, { width: 1.5 }, { height: null },
    { face: 'inherit' }, { face: '__proto__' }, { size: '1px' }, { size: 100 }, { lineHeight: 1 },
  ]) {
    data.set(key, JSON.stringify({ ...JSON.parse(raw), ...patch }))
    expect(lastWritingPosition('project', work, chapter)).toBeUndefined()
  }
  for (const bad of ['}{', 'null', '[]', '{}', ' '.repeat(1024) + raw]) {
    data.set(key, bad)
    expect(lastWritingPosition('project', work, chapter)).toBeUndefined()
  }
})

it('switching off clears the mark immediately and survives the next save without affecting other projects', () => {
  const data = storage()
  for (const id of ['project', 'other']) rememberWritingPosition(id, work, chapter, view, 360)
  expect(setWritingPositionEnabled('project', false)).toBe(true)
  rememberWritingPosition('project', work, chapter, view, 360)
  expect(writingPositionEnabled('project')).toBe(false)
  expect(lastWritingPosition('project', work, chapter)).toBeUndefined()
  expect(lastWritingPosition('other', work, chapter)?.view.start).toBe(2)
  expect(setWritingPositionEnabled('project', true)).toBe(true)
  expect(writingPositionEnabled('project')).toBe(true)
  expect(data.size).toBe(1)
  expect(lastWritingPosition('project', work, chapter)).toBeUndefined()
})

it('ignores an incomplete grapheme both when recording and when reading a saved position', () => {
  const data = storage()
  const item = { ...chapter, text: '甲👩‍💻乙。' }
  rememberWritingPosition('project', work, item, { ...view, start: 3 }, 360)
  expect(data.size).toBe(0)
  rememberWritingPosition('project', work, item, { ...view, start: 6 }, 360)
  const [[key, raw]] = data
  expect(lastWritingPosition('project', work, item)?.view.start).toBe(6)
  data.set(key, JSON.stringify({ ...JSON.parse(raw), caret: 3 }))
  expect(lastWritingPosition('project', work, item)).toBeUndefined()
})

it('ignores hidden panes, unrepresentable offsets and storage failures', () => {
  const data = storage()
  rememberWritingPosition('project', work, chapter, { ...view, start: 3 }, 360)
  rememberWritingPosition('project', work, chapter, { ...view, width: 0 }, 360)
  rememberWritingPosition('project', work, chapter, view, 0)
  expect(data.size).toBe(0)
  const denied = () => { throw new Error('Storage unavailable') }
  vi.stubGlobal('localStorage', { getItem: () => null, setItem: denied })
  expect(() => rememberWritingPosition('project', work, chapter, view, 360)).not.toThrow()
  vi.stubGlobal('localStorage', { getItem: denied, setItem: denied, removeItem: denied })
  expect(writingPositionEnabled('project')).toBe(false)
  expect(setWritingPositionEnabled('project', false)).toBe(false)
  expect(lastWritingPosition('project', work, chapter)).toBeUndefined()
})
