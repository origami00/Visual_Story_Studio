import { applyEditorChange, editorText } from '../lineEndings'
import type { Selection } from './edit'
import type { Element, Elements } from './model'

export interface Frame { lines: Elements; selection: Selection }

export function caret(key: string, start = 0): Selection {
  return { key, start, end: start }
}

export function typeIn(line: Element, value: string): Element {
  if (line.readOnly) return line
  const text = applyEditorChange(line.text, value)
  if (text === line.text) return line
  if (line.kind === 'character_cue' && line.speech &&
      (line.speech.characterId || line.speech.characterNameSnapshot !== undefined)) {
    return { ...line, text, speech: { ...line.speech, characterNameSnapshot: text } }
  }
  return { ...line, text }
}

export function updateLine(frame: Frame, next: Element, selection?: Selection): Frame {
  const index = frame.lines.findIndex(line => line.key === next.key)
  const prev = frame.lines[index]
  if (!prev || prev.readOnly || prev === next || prev.kind !== next.kind || next.readOnly) return frame
  const lines = frame.lines.slice()
  lines[index] = next
  const chosen = selection ?? frame.selection
  if (chosen.key !== next.key) return { lines, selection: chosen }
  const limit = editorText(next.text).length
  return { lines, selection: { key: next.key, start: Math.min(chosen.start, limit), end: Math.min(chosen.end, limit) } }
}

// Undo is for uncommitted UI gestures. Native revisions and the append-only
// content lineage remain the responsibility of the owning document service.
export class DraftHistory {
  private readonly past: Frame[] = []
  private readonly future: Frame[] = []
  private group?: { field: string; at: number; after: Selection }
  private readonly limit: number
  constructor(lineCount: number) {
    // Bound retained lists for very large scripts. Unchanged elements are shared.
    this.limit = Math.max(12, Math.min(120, Math.floor(500_000 / Math.max(1, lineCount))))
  }
  get canUndo() { return this.past.length > 0 }
  get canRedo() { return this.future.length > 0 }
  separate() { this.group = undefined }
  push(before: Frame, after: Frame, field?: string, at = Date.now()) {
    if (before.lines === after.lines) return
    const g = this.group
    if (!g || !field || g.field !== field || at < g.at || at - g.at > 850 ||
        before.selection.key !== g.after.key || before.selection.start !== g.after.start ||
        before.selection.end !== g.after.end) {
      if (this.past.length >= this.limit) this.past.shift()
      this.past.push(before)
    }
    this.future.length = 0
    this.group = field ? { field, at, after: after.selection } : undefined
  }
  step(current: Frame, direction: 'undo' | 'redo'): Frame | undefined {
    this.separate()
    const undo = direction === 'undo'
    const next = (undo ? this.past : this.future).pop()
    if (next) (undo ? this.future : this.past).push(current)
    return next
  }
}
