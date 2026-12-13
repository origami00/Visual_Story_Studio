import { useEffect, useState } from 'react'

export type Preferences = {
  font: number
  side: number
  right: number
  tree: boolean
  inspect: boolean
  light: boolean
  stats: boolean
}
export const defaultPreferences: Preferences = {
  font: 18, side: 249, right: 277, tree: true, inspect: true, light: false, stats: true,
}

const key = 'vss.writer.preferences.v1'
export function limit(n: number, min: number, max: number) { return Math.min(max, Math.max(min, n)) }
function load(): Preferences {
  try {
    const data = JSON.parse(localStorage.getItem(key) ?? 'null')
    const draft = { ...defaultPreferences }
    if (!data) return draft
    for (const property of ['tree', 'inspect', 'light', 'stats'] as const)
      if (typeof data[property] === 'boolean') draft[property] = data[property]
    if (Number.isInteger(data.font)) draft.font = limit(data.font, 14, 30)
    for (const property of ['side', 'right'] as const)
      if (Number.isInteger(data[property])) draft[property] = limit(data[property], 196, 470)
    return draft
  } catch { return defaultPreferences }
}
export function usePreferences() {
  const [prefs,set] = useState(load)
  function change(patch: Partial<Preferences>) { set(old => ({ ...old, ...patch })) }
  useEffect(() => {
    try { localStorage.setItem(key, JSON.stringify(prefs)) } catch { /* Keep preferences in this window. */ }
  }, [prefs])
  return [prefs,change] as const
}

// Count scalar values excluding ECMAScript whitespace. LF separates nonempty
// paragraphs; CR alone is whitespace within the same logical paragraph.
export function count(text: string) {
  let characters = text.length
  const whitespace = /\s+/g
  for (let run = whitespace.exec(text); run; run = whitespace.exec(text)) {
    characters -= run[0].length
  }
  const surrogatePairs = /[\uD800-\uDBFF][\uDC00-\uDFFF]/g
  while (surrogatePairs.test(text)) characters--

  let paragraphs = 0
  const contentLine = /[^\s][^\n]*/g
  while (contentLine.test(text)) paragraphs++
  return { characters, paragraphs }
}

// A chapter object represents an immutable editor snapshot. The directory,
// status bar and detailed statistics share its count without retaining a body.
const chapterCounts = new WeakMap<{ text: string }, Readonly<ReturnType<typeof count>>>()
export function chapterCount(chapter: { text: string }) {
  let result = chapterCounts.get(chapter)
  if (!result) {
    result = Object.freeze(count(chapter.text))
    chapterCounts.set(chapter, result)
  }
  return result
}

export function stamp(ms: number, day = false) {
  const t = new Date(ms)
  const two = (n:number) => String(n).padStart(2,'0')
  return (day ? two(t.getMonth()+1) + '/' + two(t.getDate()) + '  ' : '') + two(t.getHours()) + ':' +
    two(t.getMinutes()) + (day ? '' : ':' + two(t.getSeconds()))
}
