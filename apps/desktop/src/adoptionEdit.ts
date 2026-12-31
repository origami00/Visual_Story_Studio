import { editorText } from './lineEndings'
import { isCaretBoundary } from './lineLocation'
import type { Work } from './native'
import type { ReaderLocation } from './readerEdit'

// The comparison preview and the writer must agree on what fits in full.
export const reviewSpanLimit = 144

export interface AdoptionEdit {
  target: ReaderLocation
  rawStart: number
  removed: string
  inserted: string
  rewrite?: true
}

// The only state retained in the current writing session is one inverse
// patch. A save receipt can advance the revision without changing this text.
export type AdoptionStep = Omit<AdoptionEdit, 'target'> & {
  kind: 'undo' | 'redo'
  chapterId: string
  start: number
}
export type AdoptionResult = { work: Work; target: ReaderLocation; step: AdoptionStep }

const limit = 8 * 1024 * 1024
const supported = (part: string) => typeof part === 'string' && part.length <= reviewSpanLimit &&
  !/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f\ufffe\uffff\p{Cs}\p{Bidi_Control}]/u.test(part)

// Each CRLF contributes one extra raw unit. Avoid allocating a second
// normalized copy of a long chapter prefix on every undo and redo.
function editorLength(prefix: string) {
  let length = prefix.length
  for (let i = prefix.indexOf('\r'); i >= 0 && i < prefix.length - 1; i++) {
    if (prefix.charCodeAt(i) === 13 && prefix.charCodeAt(i + 1) === 10) { length--; i++ }
  }
  return length
}

function apply(work: Work, edit: Omit<AdoptionStep, 'kind'>, next: AdoptionStep['kind']): AdoptionResult | undefined {
  const { chapterId, rawStart, start, removed, inserted } = edit
  const matches = work.chapters.filter(item => item.id === chapterId)
  const chapter = matches[0]
  if (!chapterId || matches.length !== 1 || chapter.archived ||
      !Number.isSafeInteger(rawStart) || rawStart < 0 || rawStart > chapter.text.length ||
      !supported(removed) || !supported(inserted) || removed === inserted ||
      !chapter.text.startsWith(removed, rawStart)) return

  const oldEnd = rawStart + removed.length
  const prefix = chapter.text.slice(0, rawStart)
  if (editorLength(prefix) !== start || !isCaretBoundary(chapter.text, rawStart) || !isCaretBoundary(chapter.text, oldEnd)) return
  // Do not retain a sliced view into an entire picked file in the editor
  // or its undo record. Copy only the small, fully previewed pieces.
  const added = Array.from(inserted).join('')
  const text = prefix + added + chapter.text.slice(oldEnd)
  if (text.length > limit || (text.length * 3 > limit && new TextEncoder().encode(text).length > limit) ||
      !isCaretBoundary(text, rawStart) || !isCaretBoundary(text, rawStart + added.length)) return

  const updated = { ...chapter, text }
  return {
    work: { ...work, chapters: work.chapters.map(item => item === chapter ? updated : item) },
    target: { chapter: updated, start, end: start + editorText(added).length },
    step: { chapterId, rawStart, start, kind: next, removed: added, inserted: Array.from(removed).join(''),
      ...(edit.rewrite && { rewrite: true }) },
  }
}

export function prepareAdoption(work: Work, { target, rawStart, removed, inserted, rewrite }: AdoptionEdit) {
  const { chapter, start, end } = target
  const current = work.chapters.find(item => item.id === chapter.id)
  if (!current || chapter.archived || chapter.title !== current.title || chapter.text !== current.text ||
      !supported(removed) || end !== start + editorText(removed).length || (rewrite && !inserted)) return
  return apply(work, { chapterId: chapter.id, start, rawStart, removed, inserted, rewrite }, 'undo')
}

export function reverseAdoption(work: Work, step: AdoptionStep) {
  return apply(work, step, step.kind === 'undo' ? 'redo' : 'undo')
}
