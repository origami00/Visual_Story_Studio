import { expect, it } from 'vitest'
import { chapterTitleError, nextChapterTitle, trimChapterTitle } from './chapterLabels'
import type { Chapter } from './native'

function chapter(id: string, title: string, archived = false): Chapter {
  return { id, title, archived, text: '', updatedAt: 0 }
}

it('counts custom and duplicate names and skips titles reserved by active and archived chapters', () => {
  const chapters = [
    chapter('a', '序'), chapter('b', '第六章', true), chapter('c', '第五章'), chapter('d', '序'),
  ]
  expect(nextChapterTitle(chapters)).toBe('第七章')
  expect(nextChapterTitle(chapters.reverse())).toBe('第七章')
  expect(chapterTitleError('序')).toBe('')
})

const titleCases: [number, string][] = [
  [1, '第一章'], [2, '第二章'], [10, '第十章'], [11, '第十一章'], [20, '第二十章'],
  [99, '第九十九章'], [100, '第一百章'], [101, '第一百零一章'], [110, '第一百一十章'],
  [111, '第一百一十一章'], [1001, '第一千零一章'], [1010, '第一千零一十章'],
  [2002, '第二千零二章'], [10000, '第一万章'], [10010, '第一万零一十章'],
  [11000, '第一万一千章'], [100001, '第十万零一章'],
]
it.each(titleCases)('suggests a Chinese title for chapter %i', (number, title) => {
  const chapters = Array<Chapter>(number - 1).fill(chapter('a', '序'))
  expect(nextChapterTitle(chapters)).toBe(title)
})

it('trims Rust whitespace and preserves internal spaces and U+FEFF', () => {
  expect(trimChapterTitle('\u3000\u00a0 甲  乙\u2028\u2029')).toBe('甲  乙')
  expect(trimChapterTitle(' \ufeff序\ufeff ')).toBe('\ufeff序\ufeff')
  expect(chapterTitleError('')).not.toBe('')
  expect(chapterTitleError(' \u3000\u00a0\u2028\u2029')).not.toBe('')
  expect(chapterTitleError(' 甲\u2028乙 / : ? ')).toBe('')
  expect(chapterTitleError('\ufeff' + '甲'.repeat(100))).not.toBe('')
})

it('counts Unicode scalars after trimming, including combining characters and joiners', () => {
  const hundred = '𠮷'.repeat(95) + 'e\u0301👩‍💻'
  expect(chapterTitleError('　' + hundred + ' ')).toBe('')
  expect(chapterTitleError(hundred + '甲')).not.toBe('')
  expect(chapterTitleError('🎬'.repeat(100))).toBe('')
  expect(chapterTitleError('🎬'.repeat(101))).not.toBe('')
})

it('rejects controls even at the edges and rejects unpaired surrogates', () => {
  for (const invalid of ['\0', '\t', '\n', '\r', '\u001f', '\u007f', '\u0085', '\u009f', '\ud800', '\udfff']) {
    expect(chapterTitleError(invalid + '甲')).not.toBe('')
    expect(chapterTitleError('甲' + invalid + '乙')).not.toBe('')
    expect(chapterTitleError('甲' + invalid)).not.toBe('')
  }
})
