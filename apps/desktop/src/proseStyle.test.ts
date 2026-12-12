import { afterEach, expect, it, vi } from 'vitest'
import { defaultProse, loadMark, loadProse, readingKey, saveMark, saveProse } from './proseStyle'

function storage() {
  const data = new Map<string, string>()
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => data.set(key, value),
  })
  return data
}

afterEach(() => { vi.unstubAllGlobals() })

it('persists only supported typography and ignores corrupted settings', () => {
  const data = storage()
  const styles = { ...defaultProse, face: 'serif' as const, indent: true, width: 840, text: '私人正文' }
  saveProse(styles)
  expect(loadProse()).toEqual({ ...defaultProse, face: 'serif', indent: true, width: 840 })
  expect([...data.values()].join('')).not.toContain('私人正文')
  const key = [...data.keys()][0]
  data.set(key, JSON.stringify({ width: 0, face: 'url(foo)', readSize: '24', indent: 1 }))
  expect(loadProse()).toEqual(defaultProse)
  data.set(key, '{')
  expect(loadProse()).toEqual(defaultProse)
})

it('isolates both comparison panes and retains the paragraph through chapter reordering', () => {
  const data = storage()
  const key = readingKey('project', 'work', 'main')
  const mark = { id: 'b', mode: 'continuous' as const, paragraph: 7, fraction: 0.25, text: '私人正文' }
  saveMark(key, mark)
  expect(loadMark(key, ['c','b','a'], 'a')).toEqual({ id: 'b', mode: 'continuous', paragraph: 7, fraction: 0.25 })
  for (const other of [key + '.compare', readingKey('project', 'work', 'reference'), readingKey('other', 'work', 'main')]) {
    expect(loadMark(other, ['a','b'], 'a').id).toBe('a')
  }
  expect([...data.values()].join('')).not.toContain('私人正文')
})

it('restores only active chapters and bounds paragraph anchors', () => {
  const data = storage()
  const key = readingKey('p', 'w', 'main')
  saveMark(key, { id: 'archived', mode: 'continuous', paragraph: 50, fraction: 0.75 })
  expect(loadMark(key, ['c','b'], 'b')).toEqual({ id: 'b', mode: 'continuous', paragraph: -1, fraction: 0 })
  expect(loadMark(key, ['c'], 'gone').id).toBe('c')
  data.set(key, JSON.stringify({ id:'c', paragraph:-999, fraction:9, mode:'unknown' }))
  expect(loadMark(key, ['c'], 'c')).toEqual({ id:'c', paragraph:-1, fraction:1, mode:'chapter' })
})

it('allows reading when storage is unavailable', () => {
  const deny = () => { throw new Error('Unavailable') }
  vi.stubGlobal('localStorage', { getItem: deny, setItem: deny })
  const key = readingKey('p', 'w', 'main')
  expect(() => saveProse(defaultProse)).not.toThrow()
  expect(() => saveMark(key, loadMark(key, ['a'], 'a'))).not.toThrow()
  expect(loadProse()).toEqual(defaultProse)
})
