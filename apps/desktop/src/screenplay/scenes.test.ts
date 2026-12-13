import { expect, it } from 'vitest'
import type { Element, Elements } from './model'
import { canMoveScene, filterScenes, moveScene, sceneIndex } from './scenes'

function heading(key: string, text = '', number?: string): Element {
  return { key, kind: 'scene_heading', text, scene: { number } }
}

const sample: Elements = [
  { key: 'p', kind: 'action', text: '片名之前' },
  { key: 'q', kind: 'transition', text: '淡入' },
  { key: 'a', kind: 'scene_heading', text: '进站', scene: { setting: 'exterior', location: '江湾', time: '清晨' } },
  { key: 'b', kind: 'character_cue', text: '林叔' },
  { key: 'c', kind: 'dialogue', text: '船还没来。', speech: { characterId: 'actor-1', characterNameSnapshot: '林叔' } },
  { key: 'd', kind: 'transition', text: '切至' },
  heading('e', '乙', ' 5A '),
  { key: 'f', kind: 'voice_over', text: '天快亮了。', speech: { characterNameSnapshot: '林叔' } },
  heading('g', '丙'),
]

it('keeps the preamble outside numbered scenes and closes even empty scenes at the next heading', () => {
  const index = sceneIndex(sample)
  expect(index.map(({ key, number, start, end }) => [key, number, start, end])).toEqual([
    ['p', '', 0, 2], ['a', '1', 2, 6], ['e', '5A', 6, 8], ['g', '3', 8, 9],
  ])
  expect(index[0]).toMatchObject({ preamble: true, title: '场前段落' })
  expect(index[1]).toMatchObject({ preamble: false, title: '外景 · 江湾 · 清晨 · 进站', manual: false })
  expect(index[2].manual).toBe(true)
  expect(sample[6].scene?.number).toBe(' 5A ')
  expect(sceneIndex([heading('h'), heading('i')]).map(scene => scene.end)).toEqual([1, 2])
})

it('has no synthetic numbered scene for an empty draft or a draft without headings', () => {
  expect(sceneIndex([])).toEqual([])
  const only = sample.slice(0, 2)
  expect(sceneIndex(only)).toMatchObject([{ number: '', preamble: true, start: 0, end: 2 }])
  expect(moveScene(only, 'q', 1)).toBe(only)
  expect(sceneIndex([heading('x', '  ', '　')])[0]).toMatchObject({ number: '1', title: '未命名场景', manual: false })
})

it('flags every conflicting number, including automatic numbers, without renaming any scene', () => {
  const lines = [heading('i'), heading('ii', '', '１'), heading('iii', '', '1'),
    heading('iv', '', '5A'), heading('v', '', '５ａ'), heading('vi')]
  const index = sceneIndex(lines)
  expect(index.map(s => s.number)).toEqual(['1', '１', '1', '5A', '５ａ', '6'])
  expect(index.map(s => s.duplicate)).toEqual([true, true, true, true, true, false])
})

it('finds scene metadata, manual numbers and the first matching cue or speech in each scene', () => {
  const index = sceneIndex(sample)
  expect(filterScenes(index, ' ').map(hit => hit.targetKey)).toEqual(['p', 'a', 'e', 'g'])
  expect(filterScenes(index, '江湾').map(hit => hit.targetKey)).toEqual(['a'])
  expect(filterScenes(index, '进站').map(hit => hit.targetKey)).toEqual(['a'])
  expect(filterScenes(index, '清晨').map(hit => hit.targetKey)).toEqual(['a'])
  expect(filterScenes(index, '５ａ').map(hit => hit.targetKey)).toEqual(['e'])
  expect(index[1].speakers).toEqual([{ name: '林叔', key: 'b' }])
  expect(filterScenes(index, '林叔').map(hit => hit.targetKey)).toEqual(['b', 'f'])
  expect(filterScenes(index, 'actor-1')).toEqual([])
  expect(filterScenes(index, '天快亮了')).toEqual([])
})

it('does not treat prose or matching labels as a durable character link', () => {
  const lines: Elements = [
    { key: 'p', kind: 'action', text: '有人来了。' },
    { key: 'x', kind: 'off_screen_dialogue', text: '我在。', speech: { characterNameSnapshot: '𠮷田' } },
    heading('a', '码头'), { key: 'y', kind: 'character_cue', text: '𠮷田' },
  ]
  expect(filterScenes(sceneIndex(lines), '𠮷').map(hit => hit.targetKey)).toEqual(['x', 'y'])
  expect(lines[1].speech?.characterId).toBeUndefined()
  expect(lines[3].speech).toBeUndefined()
})

it('moves whole adjacent scenes by an inner element, keeping every original element and order within scenes', () => {
  const moved = moveScene(sample, 'c', 1)
  expect(moved.map(line => line.key)).toEqual(['p', 'q', 'e', 'f', 'a', 'b', 'c', 'd', 'g'])
  expect(sceneIndex(moved).map(s => s.number)).toEqual(['', '5A', '2', '3'])
  const restored = moveScene(moved, 'd', -1)
  expect(restored).toHaveLength(sample.length)
  restored.forEach((line, i) => expect(line).toBe(sample[i]))
  expect(sample.map(line => line.key)).toEqual(['p', 'q', 'a', 'b', 'c', 'd', 'e', 'f', 'g'])
})

it('rejects missing positions, document boundaries and moves into or out of the preamble', () => {
  expect(moveScene(sample, 'pending', 1)).toBe(sample)
  expect(moveScene(sample, 'p', 1)).toBe(sample)
  expect(moveScene(sample, 'd', -1)).toBe(sample)
  expect(moveScene(sample, 'g', 1)).toBe(sample)
  const ambiguous = [heading('a'), heading('a')]
  expect(moveScene(ambiguous, 'a', 1)).toBe(ambiguous)
  expect(canMoveScene(sceneIndex(sample), -1, 1)).toBe(false)
  expect(moveScene([], 'a', 1)).toEqual([])
})

it('protects read-only headings and inner references on either side without locking unrelated scenes', () => {
  for (const key of ['a', 'c', 'd']) {
    const guarded = sample.map(line => line.key === key ? { ...line, readOnly: true } : line)
    expect(sceneIndex(guarded)[1].readOnly).toBe(true)
    expect(moveScene(guarded, 'b', 1)).toBe(guarded)
    expect(moveScene(guarded, 'f', -1)).toBe(guarded)
    expect(moveScene(guarded, 'g', -1).map(line => line.key)).toEqual(['p', 'q', 'a', 'b', 'c', 'd', 'g', 'e', 'f'])
  }
})

it('indexes a large final scene without using the call stack to splice its contents', () => {
  const lines = [heading('a'), heading('b'), ...Array.from({ length: 130000 }, (_, i): Element =>
    ({ key: String(i), kind: 'action', text: '潮声。' }))]
  const result = moveScene(lines, '129999', -1)
  expect(result[0].key).toBe('b')
  expect(result.at(-2)?.key).toBe('129999')
  expect(result.at(-1)?.key).toBe('a')
  expect(result).toHaveLength(lines.length)
})
