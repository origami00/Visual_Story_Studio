import { expect, it } from 'vitest'
import { boundaryFinder, proofPages, proofRuns, type ProofRun } from './proof'
import type { Elements } from './model'

it('keeps the preamble outside the numbering and shows the same scene details as navigation', () => {
  const runs = proofRuns([
    { key: 'pre', kind: 'action', text: '黑场。' },
    { key: 'one', kind: 'scene_heading', text: '', scene: { setting: 'exterior', location: '天台', time: '夜', number: '8B' } },
    { key: 'two', kind: 'scene_heading', text: '天亮' },
    { key: 'cut', kind: 'transition', text: '切至：' },
  ])
  expect(runs.map(r => r.text)).toEqual(['黑场。', '8B　外景 · 天台 · 夜', '2　天亮', '切至：'])
})

it('shows a cue and directions once without writing annotations back to the source', () => {
  const lines: Elements = [
    { key: 'cue', kind: 'character_cue', text: '林', speech: { delivery: '广播' } },
    { key: 'note', kind: 'parenthetical', text: '(低声)' },
    { key: 'vo', kind: 'voice_over', text: '第一行\r\n第二行', speech: {
      characterNameSnapshot: '林', dialogueType: 'voice_over', parenthetical: '(低声)',
    } },
    { key: 'os', kind: 'off_screen_dialogue', text: '听得到。', speech: { characterNameSnapshot: '林' } },
  ]
  const before = structuredClone(lines)
  expect(proofRuns(lines).map(r => [r.key, r.text])).toEqual([
    ['cue', '林 (V.O.)'], ['cue', '（广播）'], ['note', '(低声)'],
    ['vo', '第一行\r\n第二行'], ['os', '林 (O.S.)'], ['os', '听得到。'],
  ])
  expect(lines).toEqual(before)
})

it('distinguishes same-name characters and never uses the last speaker beyond an action', () => {
  const first = { characterNameSnapshot: '阿梨', characterId: 'first' }
  const second = { ...first, characterId: 'second' }
  const runs = proofRuns([
    { key: 'a', kind: 'character_cue', text: '阿梨', speech: first },
    { key: 'b', kind: 'dialogue', text: '一', speech: first },
    { key: 'c', kind: 'dialogue', text: '二', speech: second },
    { key: 'd', kind: 'action', text: '灯熄了。' },
    { key: 'e', kind: 'dialogue', text: '三', speech: second },
    { key: 'f', kind: 'dialogue', text: '四', speech: { dialogueType: 'anonymous' } },
  ])
  expect(runs.filter(r => r.kind === 'character_cue').map(r => [r.key, r.text])).toEqual([
    ['a', '阿梨'], ['c', '阿梨'], ['e', '阿梨'], ['f', '无身份声音'],
  ])
})

it('does not attach an explicitly anonymous voice to a preceding named cue', () => {
  const runs = proofRuns([
    { key: 'actor', kind: 'character_cue', text: '阿郑', speech: { parenthetical: '沉默' } },
    { key: 'note', kind: 'parenthetical', text: '沉默' },
    { key: 'voice', kind: 'dialogue', text: '别回头。', speech: { dialogueType: 'anonymous' } },
  ])
  expect(runs.map(r => r.text)).toEqual(['阿郑', '（沉默）', '无身份声音', '别回头。'])
})

function layout(runs: readonly ProofRun[], capacity: number) {
  const metrics = runs.map(run => {
    const offsets = [0, ...Array.from(run.text.matchAll(/\r\n?|\n/g), m => m.index! + m[0].length)]
    return { rows: offsets.length, offsetAt: (row: number) => offsets[row] }
  })
  return proofPages(runs, metrics, capacity)
}

it('moves a complete scene head, speaker, direction and short speech to the next sheet', () => {
  const runs = proofRuns([
    { key: 'a', kind: 'action', text: '一\n二' },
    { key: 'h', kind: 'scene_heading', text: '站台' },
    { key: 'c', kind: 'character_cue', text: '林' },
    { key: 'p', kind: 'parenthetical', text: '小声' },
    { key: 'd', kind: 'dialogue', text: '你来啦。' },
  ])
  const pages = layout(runs, 5)
  expect(pages.map(p => p.map(r => r.key))).toEqual([['a'], ['h', 'c', 'p', 'd']])
  expect(pages.map(p => p.filter(r => r.gap).length)).toEqual([0, 1])
})

it('retains all mixed line endings, empty rows and long text on measured page seams', () => {
  const text = '𠮷\r\n\n灯🚲\r世界\n'.repeat(241)
  const runs = proofRuns([
    { key: 'c', kind: 'character_cue', text: '林' },
    { key: 'd', kind: 'dialogue', text },
  ])
  for (const size of [1, 2, 3, 9, 37]) {
    const pages = layout(runs, size)
    const parts = pages.flat().filter(r => r.key === 'd')
    expect(parts.map(p => p.text).join('')).toBe(text)
    expect(parts.slice(0, -1).every(p => p.more)).toBe(true)
    expect(parts.at(-1)?.more).toBe(false)
    expect(pages.every(p => p.length > 0 && !p[0].gap)).toBe(true)
    if (size >= 3) expect(pages[0].map(r => r.key)).toEqual(['c', 'd'])
  }
})

it('does not split Unicode graphemes, regional flags or CRLF in long unbroken runs', () => {
  for (const glyph of ['𠮷', 'e\u0301', '🇨🇳', '🚴🏽‍♀️', '\r\n']) {
    const prefix = 'A'.repeat(5000)
    const text = prefix + glyph + '晚钟'.repeat(3000)
    const boundary = boundaryFinder(text)
    expect(boundary(start => start < prefix.length)).toBe(prefix.length)
    expect(boundary(start => start < prefix.length + 1)).toBe(prefix.length + glyph.length)
    expect(boundary(() => true)).toBe(text.length)
  }
})

it('uses one blank sheet for an empty document and rejects invalid geometry', () => {
  expect(proofPages([], [])).toEqual([[]])
  expect(() => proofPages([], [], 0)).toThrow(RangeError)
  expect(() => proofPages([], [], NaN)).toThrow(RangeError)
  expect(() => proofPages([{ key: 'a', kind: 'action', text: 'x', gap: false }],
    [{ rows: Infinity, offsetAt: () => 0 }])).toThrow(RangeError)
})
