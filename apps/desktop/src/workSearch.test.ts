import { expect, it, vi } from 'vitest'
import type { Chapter, Work } from './native'
import { countWorkSearch, createWorkSearch, createWorkSearchSession, isWorkSearchCurrent, previewWorkReplacement, resolveSearchHit, searchWorkPage } from './workSearch'

function chapter(id: string, text: string, archived = false): Chapter {
  return {id, title: '同名章节', text, archived, updatedAt: 1}
}
function book(chapters: Chapter[]): Work {
  return {id: 'w', documentId: 'd', title: '书', chapters, sectioned: true, revision: 2, updatedAt: 1}
}

it('searches active chapters in work order with deterministic non-overlapping pages', () => {
  const work = book([chapter('b', '哈哈哈'), chapter('x', '哈哈', true), chapter('a', '哈哈哈哈')])
  const snapshot = createWorkSearch(work, '哈哈')
  const first = searchWorkPage(snapshot, {limit: 1})
  expect(first.hits.map(h => h.chapterId)).toEqual(['b'])
  expect(first.nextOffset).toBe(1)
  const next = searchWorkPage(snapshot, {offset: first.nextOffset!, limit: 2})
  expect(next.hits.map(h => [h.chapterId, h.start])).toEqual([['a', 0], ['a', 2]])
  expect(next.nextOffset).toBeNull()
  expect(searchWorkPage(snapshot, {offset: 999}).hits).toEqual([])
  expect(countWorkSearch(snapshot)).toEqual({total: 3, chapters: [{chapterId: 'b', count: 1}, {chapterId: 'a', count: 2}]})
})

it('maps CRLF, lone CR, LF and supplementary Unicode into textarea UTF-16 coordinates', () => {
  const work = book([chapter('a', '序😀\r\n甲\r乙\n𠮷e\u0301尾')])
  const snapshot = createWorkSearch(work, '甲\n乙\r\n𠮷')
  const hit = searchWorkPage(snapshot).hits[0]
  expect(hit).toMatchObject({rawStart: 5, rawEnd: 11, start: 4, end: 10, line: 2, column: 1, match: '甲\n乙\n𠮷'})
  expect(resolveSearchHit(work, snapshot, hit)).toEqual({chapterId: 'a', start: 4, end: 10})
  expect(searchWorkPage(createWorkSearch(work, '\ude00')).hits).toEqual([])
  expect(searchWorkPage(createWorkSearch(work, 'e\u0301')).hits).toHaveLength(1)
  expect(searchWorkPage(createWorkSearch(work, 'é')).hits).toHaveLength(0)
})

it('handles repeated-prefix patterns and never matches across chapter boundaries', () => {
  const work = book([chapter('a', 'abababac尾'), chapter('b', '头')])
  expect(searchWorkPage(createWorkSearch(work, 'ababac')).hits[0].start).toBe(2)
  expect(searchWorkPage(createWorkSearch(work, '尾头')).hits).toEqual([])
  expect(searchWorkPage(createWorkSearch(work, '')).hits).toEqual([])
  expect(countWorkSearch(createWorkSearch(work, ''))).toEqual({total: 0, chapters: []})
})

it('previews literal replacement with bounded context and preserves source', () => {
  const work = book([chapter('a', '😀前甲后😀')])
  const source = JSON.stringify(work)
  const snapshot = createWorkSearch(work, '甲')
  const result = previewWorkReplacement(work, snapshot, '$&\r\n新', {context: 2})
  expect(result.replacement).toBe('$&\n新')
  expect(result.hits[0]).toMatchObject({before: '😀前', match: '甲', after: '后😀'})
  expect(JSON.stringify(work)).toBe(source)
})

it('rejects stale text even without a changed revision, reorder, archive, identity and revision', () => {
  const work = book([chapter('a', '甲'), chapter('b', '乙')])
  const snapshot = createWorkSearch(work, '甲')
  const hit = searchWorkPage(snapshot).hits[0]
  for (const changed of [
    {...work, revision: 3}, {...work, id: 'other'}, {...work, documentId: 'other'},
    {...work, chapters: [...work.chapters].reverse()},
    {...work, chapters: [chapter('a', '丙'), work.chapters[1]]},
    {...work, chapters: [chapter('a', '甲', true), work.chapters[1]]},
  ]) {
    expect(isWorkSearchCurrent(changed, snapshot)).toBe(false)
    expect(() => resolveSearchHit(changed, snapshot, hit)).toThrow('已变化')
    expect(() => previewWorkReplacement(changed, snapshot, '新')).toThrow('已变化')
  }
})

it('caps page/query/context and refuses forged coordinates', () => {
  const work = book([chapter('a', '甲'.repeat(100_000))])
  const snapshot = createWorkSearch(work, '甲')
  expect(searchWorkPage(snapshot, {limit: 3}).hits).toHaveLength(3)
  for (const options of [{limit: 0}, {limit: 1001}, {offset: -1}, {context: 201}, {offset: NaN}]) {
    expect(() => searchWorkPage(snapshot, options)).toThrow()
  }
  expect(() => createWorkSearch(work, '甲'.repeat(4097))).toThrow()
  const hit = searchWorkPage(snapshot).hits[0]
  expect(() => resolveSearchHit(work, snapshot, {...hit, start: 1})).toThrow('位置无效')
  expect(() => resolveSearchHit(work, snapshot, {...hit, rawEnd: 100_000})).toThrow('位置无效')
})

it('seeks later pages only within the current counted snapshot and preserves ordered raw coordinates', () => {
  const work = book([
    chapter('intro', '远山'.repeat(100)),
    chapter('first', '𠮷\r\n甲😀𠮷\r甲'),
    chapter('archived', '𠮷\n甲', true),
    chapter('middle', '空行\r\n'.repeat(100)),
    chapter('last', '𠮷\n甲\r\n𠮷\r\n甲\n尾声'),
  ])
  const visited: string[] = []
  const base = createWorkSearch(work, '𠮷\n甲')
  const snapshot = {...base, chapters: base.chapters.map(chapter => ({
    id: chapter.id, title: chapter.title,
    get text() {
      visited.push(chapter.id)
      return chapter.text
    },
  }))}
  const session = createWorkSearchSession(snapshot)
  const first = session.page({limit: 1})
  expect(first).toEqual(searchWorkPage(base, {limit: 1}))
  expect(first.nextOffset).toBe(1)
  expect(session.count()).toEqual({total: 4, chapters: [
    {chapterId: 'first', count: 2}, {chapterId: 'last', count: 2},
  ]})
  visited.length = 0
  const expected = searchWorkPage(snapshot, {offset: 2, limit: 1})
  expect([...new Set(visited)]).toEqual(['intro', 'first', 'middle', 'last'])
  visited.length = 0
  expect(session.page({offset: 2, limit: 1})).toEqual(expected)
  expect([...new Set(visited)]).toEqual(['last'])
  expect(session.page({offset: 3, limit: 1}).nextOffset).toBeNull()
  expect(session.page({offset: 4, limit: 1}).hits).toEqual([])
  for (const offset of [0, 1, 2, 3, 4, 9]) {
    const options = {offset, limit: 2, context: 3}
    expect(session.page(options)).toEqual(searchWorkPage(base, options))
  }
  const local = session.page({offset: 3}).hits[0]
  expect(resolveSearchHit(work, base, local)).toEqual({chapterId: 'last', start: 5, end: 9})
  expect(() => resolveSearchHit({...work, revision: 3}, base, local)).toThrow('已变化')
})

it('discards counted chapter positions when the search worker receives a new snapshot', async () => {
  const replies: unknown[] = []
  vi.stubGlobal('postMessage', (reply: unknown) => replies.push(reply))
  vi.stubGlobal('onmessage', undefined)
  try {
    await import('./workSearch.worker')
    const {onmessage: receive} = globalThis as unknown as {onmessage: (event: {data: object}) => void}
    const first = createWorkSearch(book([chapter('a', '甲'), chapter('b', '甲'), chapter('c', '甲')]), '甲')
    receive({data: {kind: 'snapshot', requestId: 'first', snapshot: first}})
    receive({data: {kind: 'count', requestId: 'first-count'}})
    const second = createWorkSearch({...book([chapter('other', '乙乙乙')]), documentId: 'new-document'}, '乙')
    const options = {offset: 2, limit: 1}
    receive({data: {kind: 'snapshot', requestId: 'second', snapshot: second, options}})
    expect(replies.at(-1)).toEqual({requestId: 'second', page: searchWorkPage(second, options)})
    receive({data: {kind: 'count', requestId: 'second-count'}})
    expect(replies.at(-1)).toEqual({requestId: 'second-count', count: countWorkSearch(second)})
  } finally {
    vi.unstubAllGlobals()
  }
})
