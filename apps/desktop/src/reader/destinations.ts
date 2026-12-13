import type { Chapter } from '../native'
import { editorText } from '../lineEndings'
import type { Annotation, Selection } from './annotationApi'

// Retain the immutable editor string only through the guarded hand-off.
// Never send this value to the annotation command or persist it as a mark.
export interface Destination extends Selection { editorText: string }

export function validDestination(id: string | undefined, text: string, target: Destination) {
  const { start, quote } = target
  const end = start + quote.length
  return id === target.chapterId && text === target.editorText && Number.isSafeInteger(start) && start >= 0 && !!quote.trim() &&
    !/[\uDC00-\uDFFF]/.test(text.charAt(start)) && !/[\uDC00-\uDFFF]/.test(text.charAt(end)) &&
    text.startsWith(quote, start)
}

export function destination(chapter: Chapter | undefined,
  row: Pick<Annotation, 'chapterId' | 'start' | 'quote' | 'archived'>): Destination | null {
  if (!chapter || chapter.archived || row.archived || row.start === null) return null
  const text = editorText(chapter.text)
  const target = { chapterId: row.chapterId, start: row.start, quote: row.quote, editorText:text }
  return validDestination(chapter.id, text, target) ? target : null
}

// After the normal guarded chapter switch, verify the *mounted* editor too.
// Measure with a separate hidden copy of the prose styles. Do not touch the
// writer's mirror, undo stack, value, or synthetic input/composition events.
export function revealSelection(area: HTMLTextAreaElement | null, target: Destination): boolean {
  if (!area?.isConnected || !area.clientWidth || area.disabled || area.closest('[inert]') ||
    !validDestination(area.dataset.document, area.value, target)) return false
  const mirror = area.parentElement?.querySelector<HTMLElement>('.prose.mirror')
  const start = target.start
  area.focus({ preventScroll: true })
  if (document.activeElement !== area || !validDestination(area.dataset.document, area.value, target)) return false
  area.setSelectionRange(start, start + target.quote.length, 'backward')
  if (mirror) {
    const ruler = mirror.cloneNode(false) as HTMLElement
    ruler.style.width = area.clientWidth + 'px'
    const text = document.createTextNode(area.value)
    ruler.append(text)
    mirror.after(ruler)
    try {
      const range = document.createRange()
      range.setStart(text, start)
      range.setEnd(text, start + (area.value.codePointAt(start)! > 0xffff ? 2 : 1))
      const top = range.getBoundingClientRect().top - ruler.getBoundingClientRect().top
      area.scrollTop = Math.max(0, top - area.clientHeight * .3)
    } finally { ruler.remove() }
  }
  return true
}
