import { editorText } from '../lineEndings'

export const labels = {
  duplicate: '相邻重复段',
  pair: '成对符号',
  punctuation: '标点连写',
  trailing: '行尾空白',
  invisible: '特殊字符',
  placeholder: '待补标记',
} as const
export type Rule = keyof typeof labels
export type Passage = { chapterId: string; start: number; end: number; line: number; column: number }
export type Finding = Passage & { rule: Rule; previous?: Passage; expected?: string }
export type Source = { id: string; text: string; contextOnly?: boolean }
export type Report = { hits: Finding[]; limited: boolean }
export const maxFindings = 2_000
export const maxUnits = 16 * 1024 * 1024

const closing = new Map(Array.from('“《〈（「『【', (left, i) => [left, '”》〉）」』】'[i]]))
const opening = new Map(Array.from(closing, ([left, right]) => [right, left]))
// Keep whitespace runs unanchored, and check the line end after matching.
// Backtracking over a long run before non-space text would be quadratic.
const tokens = /[ \t\u00a0\u3000]+|[\u200b\u00ad\ufeff\ufffd\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]+|[，。、：；]{2,}|【待[补定改]】|\[TODO\]|[“”《》〈〉（）「」『』【】]/giu
const maxDepth = 128

// One worker owns a single immutable set of active chapters. Findings carry
// positions, never the manuscript or an unbounded excerpt, back to the UI.
export function scan(chapters: Source[], only?: Rule): Report {
  const hits: Finding[] = []
  let previous: { text: string; at: Passage } | undefined
  let limited = false
  const accepts = (rule: Rule) => !only || only === rule
  function flag(hit: Finding) {
    if (hits.length < maxFindings) hits.push(hit)
    else limited = true
  }
  for (const chapter of chapters) {
    const text = editorText(chapter.text)
    const first = hits.length
    const stack: Finding[] = []
    let pairing = accepts('pair')
    let offset = 0
    for (let line = 1; offset < text.length && !(limited && hits.length === maxFindings); line++) {
      const newline = text.indexOf('\n', offset)
      const row = text.slice(offset, newline < 0 ? text.length : newline)
      // Advance the column cursor only once across a line. DOM offsets are
      // UTF-16, while the visible column follows the editor's scalar count.
      let cursor = 0, column = 1
      function at(index: number, size: number): Passage {
        for (; cursor < index; column++) cursor += row.codePointAt(cursor)! > 0xffff ? 2 : 1
        return { chapterId: chapter.id, line, column, start: offset+index, end: offset+index+size }
      }
      const trimmed = row.trim()
      const indent = row.length - row.trimStart().length
      if (accepts('duplicate') && trimmed) {
        let units = 0, count = 0
        while (units < trimmed.length && count < 6) {
          units += trimmed.codePointAt(units)! > 0xffff ? 2 : 1
          count++
        }
        if (count === 6) {
          // An invisible character in the margin may itself be flagged before
          // the first word, so do not move the streaming column cursor here.
          const start = offset + indent
          const here = { chapterId:chapter.id, line, column:indent+1, start, end:start+trimmed.length }
          if (!chapter.contextOnly && previous?.text === trimmed) flag({ ...here, rule:'duplicate', previous:previous.at })
          previous = { text: trimmed, at: here }
        } else previous = undefined
      }
      if (!chapter.contextOnly && only !== 'duplicate') for (const match of row.matchAll(tokens)) {
        if (limited && hits.length === maxFindings) break
        const value = match[0], i = match.index
        if (closing.has(value) || opening.has(value)) {
          if (!pairing) continue
          const last = stack.at(-1)
          if (closing.has(value)) {
            // Chinese dialogue may repeat the opening quote at the start
            // of each new paragraph and close it only on the last one.
            if (value === '“' && last?.expected === '”' && last.line !== line && i === indent) continue
            if (stack.length >= maxDepth) {
              pairing = false
              limited = true
              continue
            }
            stack.push({ ...at(i,1), rule:'pair', expected:closing.get(value) })
          } else if (last?.expected === value) stack.pop()
          else flag({ ...at(i,1), rule:'pair', expected:opening.get(value) })
          continue
        }
        let rule: Rule
        if (/^[ \t\u00a0\u3000]/u.test(value)) {
          if (i + value.length !== row.length) continue
          rule = 'trailing'
        } else if (/^[，。、：；]/u.test(value)) rule = 'punctuation'
        else if (value.startsWith('【') || value.startsWith('[')) rule = 'placeholder'
        else rule = 'invisible'
        if (accepts(rule)) flag({ ...at(i,value.length), rule })
      }
      offset += row.length + 1
    }
    // Pairing can report an opener after its own paragraph was inspected.
    // Never infer a missing closer in a suffix that wasn't checked.
    if (pairing && offset >= text.length && !(limited && hits.length === maxFindings)) {
      for (const item of stack) flag(item)
    }
    // Do not connect two spans across an intervening empty chapter.
    if (previous?.at.chapterId !== chapter.id) previous = undefined
    const sorted = hits.splice(first).sort((a,b) => a.start - b.start || a.end - b.end)
    hits.push(...sorted)
    if (limited && hits.length === maxFindings) break
  }
  return { hits, limited }
}
