import { expect, it } from 'vitest'
import { chapterRange, exportChapters, moveChapter, toggleChapter } from './exportSelection'
import type { Chapter } from './native'

function chapter(id: string, archived = false): Chapter {
  return { id, title: '序', text: '', archived, updatedAt: 0 }
}

it('numbers duplicate titles by active manuscript order and retains distinct IDs', () => {
  const catalog = exportChapters([chapter('c'), chapter('b', true), chapter('a')])
  expect(catalog).toEqual([{ id: 'c', title: '序', number: 1 }, { id: 'a', title: '序', number: 2 }])
  expect(chapterRange(catalog.map(row => row.id), '1', '2')).toEqual(['c', 'a'])
})

it('validates inclusive ordinal ranges in large works', () => {
  const all = Array.from({ length: 12000 }, (_, i) => 'c' + i)
  expect(chapterRange(all, '11999', '12000')).toEqual(['c11998', 'c11999'])
  expect(chapterRange(all, '4', '4')).toEqual(['c3'])
  for (const [start, end] of [['', '2'], ['0', '3'], ['3', '2'], ['2', '12001'], ['1.1', '2'], ['1e2', '110']]) {
    expect(chapterRange(all, start, end)).toEqual([])
  }
})

it('retains custom order across removal, re-selection and adjacent moves', () => {
  const original = ['d', 'c', 'a']
  const selected = toggleChapter(toggleChapter(original, 'c'), 'c')
  expect(selected).toEqual(['d', 'a', 'c'])
  expect(moveChapter(selected, 'd', 1)).toEqual(['a', 'd', 'c'])
  expect(moveChapter(selected, 'c', -1)).toEqual(['d', 'c', 'a'])
  expect(moveChapter(selected, 'd', -1)).toBe(selected)
  expect(moveChapter(selected, 'c', 1)).toBe(selected)
  expect(moveChapter(selected, 'b', 1)).toBe(selected)
  expect(original).toEqual(['d', 'c', 'a'])
})
