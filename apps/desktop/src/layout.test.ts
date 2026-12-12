import { expect, it } from 'vitest'
import { arrange, joinViews, leaves, projected, removeView, splitView, validLayout, type View } from './layout'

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

it('never drops the manuscript when merging, closing a side pane or shrinking the window', () => {
  const { areas } = arrange(layout, 1100, 720)
  expect(joinViews(layout, areas, reference, manuscript)).toEqual(layout)
  expect(removeView(layout, manuscript.id)).toEqual(layout)
  expect(joinViews(layout, areas, manuscript, reference)).toEqual(manuscript)
  expect(projected(layout, 600, 500, 'script')).toEqual(manuscript)
  expect(leaves(layout)).toEqual([manuscript, reference])
})
