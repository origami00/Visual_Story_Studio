import type { Chapter, Work } from '../native'
import { chapterCount } from '../settings'

export interface Counts {
  net: number
  characters: number
  han: number
  paragraphs: number
}

// Like Writing, reuse counts for immutable chapters. Keep no body copies.
// Net here means letters and numbers, not growth over a time period.
const cache = new WeakMap<Chapter, Readonly<Counts>>()
const word = /[\p{L}\p{N}]/u
const han = /[\p{Unified_Ideograph}〇]/u

function measure(chapter: Chapter) {
  const saved = cache.get(chapter)
  if (saved) return saved
  let net = 0, chinese = 0
  for (const ch of chapter.text) {
    if (word.test(ch)) net++
    if (han.test(ch)) chinese++
  }
  const counts = Object.freeze({ ...chapterCount(chapter), net, han:chinese })
  cache.set(chapter, counts)
  return counts
}

export function summarize(work: Work, chapterId: string) {
  const total: Counts = { net:0, characters:0, han:0, paragraphs:0 }
  const chapters: { id:string; title:string; counts:Readonly<Counts> }[] = []
  let current: Readonly<Counts> | null = null
  for (const ch of work.chapters) {
    if (ch.archived) continue
    const counts = measure(ch)
    chapters.push({ id:ch.id, title:ch.title, counts })
    if (ch.id === chapterId) current = counts
    total.net += counts.net
    total.characters += counts.characters
    total.han += counts.han
    total.paragraphs += counts.paragraphs
  }
  return { chapters, current, total }
}
