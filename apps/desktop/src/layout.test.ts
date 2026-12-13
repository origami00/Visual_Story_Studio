import { expect, it } from 'vitest'
import { arrange, dockView, fits, joinViews, leaves, measure, projected, removeView, splitView, validLayout, type View } from './layout'

const manuscript: View = { kind: 'script', id: 'script' }
const reference: View = { kind: 'preview', id: 'side' }
const layout = splitView(manuscript, manuscript, 'x', 0.6, false, reference, 'split')

it('does not restore a missing or duplicated manuscript or a cached body from preferences', () => {
  expect(validLayout(layout)).toBe(true)
  for (const invalid of [
    reference, { ...layout, second: manuscript }, { ...layout, second: { ...reference, id: 'script' } },
    { ...manuscript, text: '不可保存到偏好设置的正文' }, { ...layout, ratio: -1 }, { ...layout, first: null },
  ]) expect(validLayout(invalid)).toBe(false)
})

it('docks existing panes at any edge without remounting the manuscript or references', () => {
  const other: View = { kind: 'preview', id: 'other' }
  const desk = splitView(layout, reference, 'y', .5, false, other, 'right')
  for (const axis of ['x', 'y'] as const) {
    for (const before of [true, false]) {
      const moved = dockView(desk, 'script', other.id, axis, before, 'moved')
      expect(validLayout(moved)).toBe(true)
      expect(leaves(moved)).toEqual(before ? [reference, manuscript, other] : [reference, other, manuscript])
      expect(leaves(moved).find(view => view.id === 'script')).toBe(manuscript)
      const [width, height] = measure(moved)
      expect(fits(moved, { width, height })).toBe(true)
      expect(fits(moved, { width: width - 1, height })).toBe(false)
      expect(leaves(projected(moved, 360, 320, 'script'))).toEqual([manuscript])
    }
  }
  expect(dockView(desk, reference.id, reference.id, 'x', true, 'moved')).toBe(desk)
  expect(dockView(desk, other.id, 'missing', 'x', true, 'moved')).toBe(desk)
})

it('never drops the manuscript when merging, closing a side pane or shrinking the window', () => {
  const { areas } = arrange(layout, 1100, 720)
  expect(joinViews(layout, areas, reference, manuscript)).toEqual(layout)
  expect(removeView(layout, manuscript.id)).toEqual(layout)
  expect(joinViews(layout, areas, manuscript, reference)).toEqual(manuscript)
  expect(projected(layout, 600, 500, 'script')).toEqual(manuscript)
  expect(leaves(layout)).toEqual([manuscript, reference])
})

it('persists only history geometry and projects a usable manuscript and timeline in a narrow desk', () => {
  const history: View = {kind:'history',id:'versions'}
  const tree: View = {kind:'tree',id:'tree'}
  const pair = splitView(manuscript, manuscript, 'x', .7, false, history, 'pair')
  const desk = splitView(pair, manuscript, 'x', .22, true, tree, 'tree-script')
  expect(validLayout(JSON.parse(JSON.stringify(desk)))).toBe(true)
  expect(validLayout({...pair, second:{...history, text:'旧稿'}})).toBe(false)
  const narrow = projected(desk, 740, 415, 'script')
  expect(leaves(narrow)).toEqual([manuscript, history])
  expect(arrange(narrow,740,415).areas[1].rect.width).toBeGreaterThanOrEqual(308)
  expect(projected(desk,740,415,'script','versions')).toEqual(history)
  expect(leaves(desk)).toEqual([tree,manuscript,history])
})
