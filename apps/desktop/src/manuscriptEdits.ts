import { applyEditorChange, editorText, type EditorRange } from './lineEndings'
import { difference, type Patch } from './linkedViews/history'

// The browser and linked views undo LF text. Keep the spelling of changed
// breaks for this chapter view only. Neither history nor saving depends on
// this cache, and a cache hit must explain the editor's entire new value.
export class ManuscriptEdits {
  private entries: (Patch & { length: number })[] = []
  private cursor = 0

  apply(original: string, value: string, range?: EditorRange, kind?: string, pasted?: string): string {
    const redo = kind === 'historyRedo'
    const history = redo || kind === 'historyUndo'
    const entry = history && this.entries[redo ? this.cursor : this.cursor - 1]
    if (entry) {
      const { start, length, removed, inserted } = entry
      const from = redo ? removed : inserted
      const to = redo ? inserted : removed
      if (original.length === length + (redo ? 0 : inserted.length - removed.length) &&
          original.startsWith(from, start)) {
        const candidate = original.slice(0, start) + to + original.slice(start + from.length)
        if (editorText(candidate) === value) {
          this.cursor += redo ? 1 : -1
          return candidate
        }
      }
    }

    // A paste can introduce CR or CRLF even in a previously LF-only
    // document. Trust the raw replacement only for this exact DOM edit.
    const paste = kind === 'insertFromPaste' && pasted !== undefined && editorText(pasted) === value
    const next = paste ? pasted : applyEditorChange(original, value, range)
    if (next === original) return original
    if (!history) this.entries.splice(this.cursor)
    if (!this.entries.length && !original.includes('\r') && !(paste && next.includes('\r'))) return next
    const patch = difference(original, next)
    if (!/[\r\n]/.test(patch.removed) && !/[\r\n]/.test(patch.inserted)) return next
    // Don't try to play through an unrelated undo group or a large paste.
    if (history || patch.removed.length + patch.inserted.length > 32_768) {
      this.entries = []
    } else {
      this.entries.push({ ...patch, length: original.length })
      if (this.entries.length > 64) this.entries.shift()
    }
    this.cursor = this.entries.length
    return next
  }
}
