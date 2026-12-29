import { expect, it } from 'vitest'
import type { Chapter, Work } from './native'
import { createWorkSearch, matchesReplacementReceipt, type WorkReplacementTarget } from './workSearch'

const chapter = (id: string, text: string, archived = false): Chapter =>
  ({id, title: '同名章', text, updatedAt: 1, archived})
const previous: Work = {
  id: 'work', title: '文稿', documentId: 'doc', updatedAt: 1, sectioned: true, revision: 4,
  chapters: [
    chapter('a', '𠮷X\r\nX\rX\n'), chapter('hidden', 'X\rX', true),
    chapter('b', 'X🌊XX'), chapter('unchanged', 'X\r\n'),
  ],
}
const targets: WorkReplacementTarget[] = [
  {chapterId: 'a', count: 1, selection: {mode: 'include', total: 3, ordinals: [2]}},
  {chapterId: 'b', count: 2, selection: {mode: 'exclude', total: 3, ordinals: [1]}},
]
const receipt: Work = {
  ...previous, updatedAt: 2, revision: 6,
  chapters: [
    chapter('a', '𠮷X\r\n新\r\n字\rX\n'), previous.chapters[1],
    chapter('b', 'X🌊新\n字新\n字'), previous.chapters[3],
  ],
}
const snapshot = createWorkSearch(previous, 'X')
const check = (reply: Work, plan = targets) =>
  matchesReplacementReceipt(previous, reply, snapshot, '新\n字', plan)

it('checks the precise subset in every targeted chapter before accepting a matching revision', () => {
  expect(check(receipt)).toBe(true)
  const mutations: ((reply: Work) => unknown)[] = [
    r => r.documentId = 'other',
    r => r.id = 'other',
    r => r.title = 'different',
    r => r.sectioned = false,
    r => r.revision++,
    r => r.chapters.reverse(),
    r => r.chapters.pop(),
    r => r.chapters.push(chapter('extra', '')),
    r => r.chapters[1].archived = false,
    r => r.chapters[1].text = 'X\nX',
    r => r.chapters[3].id = 'other',
    r => r.chapters[3].title = 'different',
    r => r.chapters[3].text = 'X\n',
    r => r.chapters[0].text = '𠮷新\r\n字\r\nX\rX\n',
    r => r.chapters[0].text = '𠮷X\n新\r\n字\rX\n',
    r => r.chapters[0].text += '尾巴',
    r => r.chapters[2].text = '新\n字🌊X新\n字',
    r => r.chapters[2].text = 'X🌊新\n字新\n',
  ]
  for (const change of mutations) {
    const altered = structuredClone(receipt)
    change(altered)
    expect(check(altered), change.toString()).toBe(false)
  }
  expect(check(receipt, [...targets].reverse())).toBe(false)
  expect(check(receipt, [targets[0], targets[0]])).toBe(false)
  expect(check(receipt, [{chapterId: 'a', count: 1}, targets[1]])).toBe(false)
})

it('validates legacy whole-chapter deletion, independent CR/LF boundaries and multiline searches', () => {
  const verify = (text: string, query: string, replacement: string, count: number, result: string) => {
    const work = {...previous, chapters: [chapter('a', text)]}
    const updated = {...work, revision: work.revision + 1, chapters: [chapter('a', result)]}
    return matchesReplacementReceipt(work, updated, createWorkSearch(work, query), replacement,
      [{chapterId: 'a', count}])
  }
  expect(verify('首\rXX\n尾', 'X', '', 2, '首\r\n\n尾')).toBe(true)
  expect(verify('首\rXX\n尾', 'X', '', 2, '首\r\n尾')).toBe(false)
  expect(verify('甲\r\n乙甲\r乙甲\n乙', '甲\n乙', '𠮷\n', 3, '𠮷\r\n'.repeat(3))).toBe(true)
  expect(verify('aaaaa', 'aa', 'a', 2, 'aaa')).toBe(true)
})

it('checks a long chapter using only the one skipped ordinal', () => {
  const total = 1_000_000
  const work = {...previous, chapters: [chapter('a', 'X'.repeat(total))]}
  const updated = {...work, revision: work.revision + 1, chapters: [chapter('a', 'X')]}
  expect(matchesReplacementReceipt(work, updated, createWorkSearch(work, 'X'), '', [
    {chapterId: 'a', count: total - 1, selection: {mode: 'exclude', total, ordinals: [500_000]}},
  ])).toBe(true)
})
