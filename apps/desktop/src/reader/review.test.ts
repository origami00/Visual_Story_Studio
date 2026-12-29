import { describe, expect, it } from 'vitest'
import type { Action, Annotation } from './annotationApi'
import { checkedMarks, confirmAnnotation } from './annotationReceipt'
import { afterReview, allMarks, changeFilter, chapterDirectory, orderedMarks, reviewMarks, type ReviewFilter } from './review'

const chapters = chapterDirectory(['one', 'archive', 'two'].map(id => ({
  id, title: '渡口', text: '灯，灯。', archived: id === 'archive', updatedAt: 10,
})))
function mark(id: string, patch: Partial<Annotation> = {}): Annotation {
  return { id, version: 1, kind: 'logic_issue', status: 'open', chapterId: 'one', body: '潮位？',
    start: 0, quote: '灯', updatedAt: 1, archived: false, readOnly: false, ...patch }
}
const rows = [
  mark('z', { chapterId: 'two', updatedAt: 123 }),
  mark('orphan', { start: null, kind: 'author_note' }),
  mark('late', { start: 2, status: 'resolved' }),
  mark('early', { updatedAt: 33 }),
  mark('archive', { chapterId: 'archive', archived: true, readOnly: true }),
  mark('folded', { status: 'dismissed' }),
  mark('bookmark', { body: '', kind: 'bookmark' }),
]
const order = orderedMarks(checkedMarks(rows, chapters), chapters)
function review(filter: Partial<ReviewFilter>, list = order) {
  return reviewMarks(list, chapters, 'one', { ...allMarks, ...filter })
}
const ids = (filter: Partial<ReviewFilter>) => review(filter).visible.map(row => row.id)

describe('review in manuscript order', () => {
  it('keeps a stable order through a timestamp change, duplicate titles and quotes, orphaning and archives', () => {
    expect(ids({})).toEqual(['bookmark', 'early', 'late', 'orphan', 'z', 'archive'])
    expect(ids({ group: 'lost' })).toEqual(['orphan'])
    expect(ids({ group: 'archived' })).toEqual(['archive'])
    expect(ids({ group: 'dismissed' })).toEqual(['folded'])
    expect(ids({ scope: 'chapter', query: '渡口', group: 'note' })).toEqual(['early', 'late', 'orphan'])
    expect(ids({ query: '2 · 渡口' })).toEqual(['z'])
    expect(ids({ group: 'bookmark', query: '灯' })).toEqual(['bookmark'])
    expect(orderedMarks([...rows].reverse(), chapters)).toEqual(order)
    expect(rows[0].id).toBe('z')
  })

  it('counts only annotations in the progress bar, retaining the denominator across status tabs', () => {
    expect(review({})).toMatchObject({ open: 4, resolved: 1, total: 6 })
    const group = { scope: 'chapter', kind: 'logic_issue', query: ' 潮位 ' } as const
    for (const status of ['all', 'resolved', 'open'] as const)
      expect(review({ ...group, status })).toMatchObject({ open: 1, resolved: 1, total: 2 })
    expect(ids({ ...group, status: 'open' })).toEqual(['early'])
    expect(ids({ ...group, status: 'resolved' })).toEqual(['late'])
    expect(ids({ query: '作者笔记' })).toEqual(['orphan'])
    const filtered: ReviewFilter = { ...allMarks, ...group, status: 'open' }
    expect(changeFilter(filtered, { group: 'bookmark' })).toMatchObject({ status: 'all', kind: 'all' })
    expect(changeFilter(filtered, { group: 'dismissed' }).status).toBe('all')
  })

  it('advances to the successor, wraps to remaining matches, then stops within the same filter', () => {
    const filter: ReviewFilter = { ...allMarks, status: 'open' }
    const saved = mark('marked', { status: 'resolved', version: 2 })
    const action: Action = { op: 'setStatus', status: 'resolved', id: saved.id, version: 1 }
    const left = [mark('before'), mark('after')]
    expect(afterReview(action, saved, filter, 1, left)).toMatchObject({ selected: 'after', filter })
    expect(afterReview(action, saved, filter, 2, left)).toMatchObject({ selected: 'before', filter })
    expect(afterReview(action, saved, filter, 0, [])).toMatchObject({ selected: '', filter })
    expect(afterReview(action, saved, allMarks, 0, [saved])).toMatchObject({ selected: saved.id })
  })

  it('reveals a newly attached note hidden by the old filter and keeps the exact previous search', () => {
    const filter: ReviewFilter = { ...allMarks, group: 'lost', query: '渡口' }
    const result = afterReview({ op: 'reattach', id: 'orphan', version: 1,
      target: { chapterId: 'one', quote: '灯', start: 0 } }, mark('orphan'), filter, 0, [])
    expect(result).toMatchObject({ selected: 'orphan', filter: allMarks, previous: filter })
  })

  it('restores even an unqualified dismissed-items filter after creating a mark', () => {
    const filter: ReviewFilter = { ...allMarks, group: 'dismissed' }
    const result = afterReview({ op: 'create', kind: 'logic_issue', body: '潮位？',
      target: { chapterId: 'one', quote: '灯', start: 0 } }, mark('new'), filter, 0, [mark('old')])
    expect(result).toMatchObject({ selected: 'new', filter: allMarks, previous: filter })
  })

  it('can address all ten thousand distinct marks, independent of service ordering', () => {
    const many = Array.from({ length: 10_000 }, (_, i) => mark(String(i).padStart(5, '0')))
    expect(review({}, orderedMarks(checkedMarks(many.slice().reverse(), chapters), chapters)).visible).toEqual(many)
    expect(() => checkedMarks([...many, mark('extra')], chapters)).toThrow()
  })
})

describe('service readback', () => {
  const prior = [mark('a'), mark('b')]
  const action: Action = { op: 'setStatus', status: 'resolved', id: 'a', version: 1 }
  const receipt = { id: 'a', version: 2 }
  const next = [mark('b'), mark('a', { status: 'resolved', version: 2, updatedAt: 2 })]

  it.each([{ id: 'a' }, { id: '' }, { id: 42 }, { chapterId: 'unknown' }, { start: -3 },
    { status: 'ignored' }, { archived: true }, { readOnly: 1 }, { kind: 'constructor' }, { version: 0 }])(
    'stops on duplicated or malformed mark %j', fields => {
      expect(() => checkedMarks([prior[0], { ...prior[1], ...fields } as Annotation], chapters)).toThrow()
    })

  it('requires the exact new revision, action fields, target and other marks before reporting success', () => {
    expect(confirmAnnotation(prior, next, action, receipt)).toBe(next[1])
    for (const invalid of [null, {}, { ...receipt, version: 1 }, { ...receipt, id: 'b' }])
      expect(() => confirmAnnotation(prior, next, action, invalid as typeof receipt)).toThrow()
    for (const patch of [{ version: 3 }, { status: 'open' }, { chapterId: 'two' }, { quote: '海' },
      { start: 2 }, { body: '潮' }, { kind: 'bookmark' }, { readOnly: true }, { updatedAt: 0 }] as const)
      expect(() => confirmAnnotation(prior, [next[0], { ...next[1], ...patch }], action, receipt)).toThrow()
    expect(() => confirmAnnotation(prior, [next[1]], action, receipt)).toThrow()
    expect(() => confirmAnnotation(prior, [mark('b', { version: 2 }), next[1]], action, receipt)).toThrow()
  })

  it('confirms each action against a new list even when another row has the exact same quote', () => {
    const target = { chapterId: 'two', start: 2, quote: '灯' }
    const create: Action = { op: 'create', kind: 'logic_issue', body: '潮位？', target }
    const added = mark('c', target)
    expect(confirmAnnotation(prior, [added, ...prior], create, added)).toBe(added)
    expect(() => confirmAnnotation(prior, [added, ...prior], create, prior[1])).toThrow()
    const edit: Action = { op: 'edit', id: 'a', version: 1, body: '已改' }
    expect(() => confirmAnnotation(prior, [mark('a', { version: 2 }), prior[1]], edit, receipt)).toThrow()
    expect(confirmAnnotation(prior, [mark('a', { version: 2, body: '已改' }), prior[1]], edit, receipt).body).toBe('已改')
    const reattach: Action = { op: 'reattach', id: 'a', version: 1, target }
    expect(() => confirmAnnotation(prior, [mark('a', { version: 2 }), prior[1]], reattach, receipt)).toThrow()
    expect(confirmAnnotation(prior, [mark('a', { ...target, version: 2 }), prior[1]], reattach, receipt).chapterId).toBe('two')
  })
})
