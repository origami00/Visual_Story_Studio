import type { Chapter } from './native'

const places = [
  [100_000_000, '亿'], [10_000, '万'], [1_000, '千'], [100, '百'], [10, '十'],
] as const

function chineseNumber(value: number, leading = true): string {
  for (const [place, unit] of places) {
    if (value < place) continue
    const count = Math.floor(value / place)
    const rest = value % place
    // Drop the first 一 in 十一, but keep it in 一百一十一.
    const prefix = leading && place === 10 && count === 1 ? '' : chineseNumber(count, leading)
    if (!rest) return prefix + unit
    const gap = rest < place / 10 ? '零' : ''
    return prefix + unit + gap + chineseNumber(rest, false)
  }
  return '零一二三四五六七八九'[value]
}

export function nextChapterTitle(chapters: Chapter[]): string {
  // Archived chapters keep their titles and can be restored.
  const used = new Set(chapters.map(chapter => chapter.title))
  for (let number = chapters.length + 1; ; number++) {
    const title = '第' + chineseNumber(number) + '章'
    if (!used.has(title)) return title
  }
}

// Rust str::trim uses Unicode White_Space. JS trim also strips U+FEFF.
export function trimChapterTitle(title: string): string {
  const whitespace = /\p{White_Space}/u
  let start = 0
  let end = title.length
  while (start < end && whitespace.test(title[start])) start++
  while (start < end && whitespace.test(title[end - 1])) end--
  return title.slice(start, end)
}

export function chapterTitleError(title: string): string {
  // Like ids::title, reject controls before trimming. Lone surrogates cannot form Rust strings.
  if (/[\p{Cc}\p{Cs}]/u.test(title)) return '章节名称不能包含控制字符或无效字符。'
  const trimmed = trimChapterTitle(title)
  if (!trimmed) return '请输入章节名称。'
  if (!/^.{1,100}$/su.test(trimmed)) return '章节名称最多可包含 100 个字符。'
  return ''
}
