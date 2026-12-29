import { expect, it } from 'vitest'
import type { Work } from './native'
import { createWorkSearch, createWorkSearchSession, searchWorkPage, type WorkReplacementTarget } from './workSearch'
import { isSelected, readSelection, replacementTargets, selectChapters, selectHits, selectedInChapter } from './workSearchSelection'

const chapter = (id: string, text: string, archived = false) => ({ id, text, title: '同名章节', updatedAt: 1, archived })
const work: Work = {
  id: 'w', documentId: 'd', title: '合成文稿', updatedAt: 1, revision: 5, sectioned: true,
  chapters: [
    chapter('a', '𠮷X\r\nX\rX\n' + 'X'.repeat(28)), chapter('hidden', 'XXXX', true),
    chapter('empty', '没有命中'), chapter('b', 'X🌊XX'),
  ],
}
const snapshot = createWorkSearch(work, 'X')

it('keeps chapter-local ordinals across mixed line endings, page boundaries and identical titles', () => {
  const session = createWorkSearchSession(snapshot)
  const first = session.page({limit: 30})
  const count = session.count()
  const last = session.page({offset: first.nextOffset!})
  expect(first.hits[1]).toMatchObject({chapterNumber: 1, ordinal: 2, rawStart: 5, start: 4, line: 2})
  expect(last.hits.map(h => [h.chapterNumber, h.ordinal])).toEqual([[1, 31], [3, 1], [3, 2], [3, 3]])
  let selection = selectHits(new Map(), [last.hits[0], first.hits[1]], true)
  selection = selectChapters(selection, ['b'], true)
  selection = selectHits(selection, [last.hits[2]], false)
  const targets = replacementTargets(count, selection)
  expect(targets).toEqual([
    {chapterId: 'a', count: 2, selection: { mode: 'include', total: 31, ordinals: [2, 31] }},
    {chapterId: 'b', count: 2, selection: { mode: 'exclude', total: 3, ordinals: [2] }},
  ])
  const review = session.page({targets, limit: 2})
  expect(review.hits).toEqual([first.hits[1], last.hits[0]])
  expect(review.nextOffset).toBe(2)
  const second = session.page({targets, offset: review.nextOffset!})
  expect(second.hits).toEqual([last.hits[1], last.hits[3]])
  expect(second.nextOffset).toBeNull()
  expect(session.page({targets, offset: 4}).hits).toEqual([])
  expect(session.page({offset: 30})).toEqual(last)
  expect(searchWorkPage(snapshot, {targets, offset: 2})).toEqual(second)
  expect(replacementTargets(count, readSelection(count, targets))).toEqual(targets)
})

it('never selects unseen chapters by default and clearing a mixed page leaves earlier choices intact', () => {
  const session = createWorkSearchSession(snapshot)
  const count = session.count()
  expect(replacementTargets(count, new Map())).toEqual([])
  expect(session.page({targets: []}).hits).toEqual([])
  const all = selectChapters(new Map(), ['b', 'a'], true)
  expect(replacementTargets(count, all)).toEqual(count.chapters)
  const page = session.page({offset: 30})
  const reduced = selectHits(all, page.hits, false)
  expect(selectedInChapter(reduced, 'b', 3)).toBe(0)
  expect(isSelected(reduced, 'a', 30)).toBe(true)
  expect(isSelected(reduced, 'a', 31)).toBe(false)
  expect(replacementTargets(count, reduced)).toEqual([
    {chapterId: 'a', count: 30, selection: {mode: 'exclude', total: 31, ordinals: [31]}},
  ])
  expect(replacementTargets(count, selectHits(reduced, page.hits, true))).toEqual(count.chapters)
  expect(replacementTargets(count, selectHits(new Map(), [...page.hits].reverse(), true))[1]).toEqual(count.chapters[1])
  expect(replacementTargets(count, all)).toEqual(count.chapters)
})

it('keeps the empty and partial selections distinct from the legacy all-chapter request', () => {
  const session = createWorkSearchSession(snapshot)
  const subset = {mode: 'include' as const, total: 31, ordinals: [1, 3]}
  const partial = {chapterId: 'a', count: 2, selection: subset}
  const other = {chapterId: 'b', count: 3}
  const invalid = [
    [other, partial], [other, other], [{chapterId: 'hidden', count: 4}],
    [{chapterId: 'a', count: 2}], [{...partial, count: 0}],
    ...[null, {}, {...subset, mode: 'all'}, {...subset, total: 30}, {...subset, mode: 'exclude'},
      ...[[], [0, 2], [1, 1], [3, 1], [1, 32], [1.5, 2]].map(ordinals => ({...subset, ordinals})),
    ].map(selection => [{...partial, selection}]),
  ]
  for (const targets of invalid) {
    expect(() => session.page({targets: targets as WorkReplacementTarget[]})).toThrow('与预览不符')
  }
})

it('charges space only for explicit exceptions to an entire long chapter', () => {
  const total = 12_000_000
  const all = selectChapters(new Map(), ['novel'], true)
  const exceptLast = selectHits(all, [{chapterId: 'novel', ordinal: total}], false)
  expect(replacementTargets({total, chapters: [{chapterId: 'novel', count: total}]}, exceptLast)).toEqual([
    {chapterId: 'novel', count: total - 1, selection: { mode: 'exclude', total, ordinals: [total] }},
  ])
})

it('counts a skipped occurrence before checking the next non-overlapping hit', () => {
  const repeated = createWorkSearch({...work, chapters: [chapter('a', 'aaaaa')]}, 'aa')
  const targets: WorkReplacementTarget[] = [{
    chapterId: 'a', count: 1, selection: { mode: 'include', total: 2, ordinals: [2] },
  }]
  expect(searchWorkPage(repeated, {targets}).hits).toMatchObject([{ordinal: 2, start: 2, end: 4}])
})
