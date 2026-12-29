import type { Project, Work } from '../native'
import { editorText } from '../lineEndings'
import { isCaretBoundary } from '../lineLocation'
import type { Finding, Passage, Rule } from './scan'

export interface Session {
  projectId: string
  documentId: string
  workId: string
  revision: number
  chapterId: string
  start: number
  key: string
  rule?: Rule
  scope: string
  skipped: ReadonlySet<string>
}

export function hitKey(hit: Finding) {
  return [hit.chapterId, hit.rule, hit.start, hit.end].join('/')
}

export function nearest(hits: Finding[], order: Map<string, number>, revision: number, cursor?: Session) {
  if (!cursor || !order.has(cursor.chapterId)) return 0
  // Several rules may point to the same character. After editing, the
  // former key is no longer evidence that it is the same finding.
  if (cursor.revision === revision) {
    const exact = hits.findIndex(hit => hitKey(hit) === cursor.key)
    if (exact >= 0) return exact
  }
  const index = order.get(cursor.chapterId)!
  const next = hits.findIndex(h => h.chapterId === cursor.chapterId
    ? h.start >= cursor.start : order.get(h.chapterId)! > index)
  return next < 0 ? 0 : next
}

// Even a matching revision is not enough if the text, order or owner of
// a chapter has changed. In particular, duplicate pairs can span chapters.
export function verifySource(projectId: string, source: Work, project: Project) {
  const current = project.works.filter(w => w.documentId === source.documentId)
  if (project.id !== projectId || current.length !== 1 || project.drafts?.length || project.creativeDrafts?.length) return false
  const work = current[0]
  if (work.id !== source.id || work.revision !== source.revision || work.title !== source.title) return false
  const live = work.chapters.filter(ch => !ch.archived)
  const scanned = source.chapters.filter(ch => !ch.archived)
  return live.length === scanned.length && live.every((ch,i) =>
    ch.id === scanned[i].id && ch.text === scanned[i].text && ch.title === scanned[i].title)
}

export function passageText(work: Work, target: Passage) {
  const chapters = work.chapters.filter(ch => !ch.archived && ch.id === target.chapterId)
  if (chapters.length !== 1) return
  const text = editorText(chapters[0].text)
  const {start,end} = target
  if (start < end && isCaretBoundary(text,start) && isCaretBoundary(text,end)) return text
}

const hidden: Record<string,string> = {
  ' ': '·', '\t': '⇥', '\u3000': '□', '\u00a0': '⍽', '\u200b': '⟨零宽空格⟩',
  '\ufeff': '⟨BOM⟩', '\u00ad': '⟨软连字符⟩', '\ufffd': '⟨替换字符⟩',
}

export function markText(hit: Finding, value: string) {
  if (hit.rule !== 'invisible' && hit.rule !== 'trailing') return value
  return Array.from(value, c => hidden[c] ?? '⟨U+'+c.charCodeAt(0).toString(16).toUpperCase().padStart(4,'0')+'⟩').join('')
}

// Context is a visual aid. Preserve original offsets and avoid splitting
// surrogate pairs at preview edges, including on extremely long lines.
export function preview(text: string, hit: Finding, size = 72) {
  const {start,end} = hit
  let left = Math.max(0,start-size)
  let middle = Math.min(end, start+size)
  let right = Math.min(text.length,end+size)
  if (/[\udc00-\udfff]/u.test(text.charAt(left))) left++
  if (/[\udc00-\udfff]/u.test(text.charAt(middle))) middle--
  if (/[\udc00-\udfff]/u.test(text.charAt(right))) right--
  const marked = markText(hit,text.slice(start,middle))
  return {
    before: (left > 0 ? '…' : '') + text.slice(left,start),
    focus: marked + (middle < end ? '…' : ''),
    after: text.slice(end,right) + (right < text.length ? '…' : ''),
  }
}
