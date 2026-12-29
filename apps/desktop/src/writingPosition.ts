import { editorText } from './lineEndings'
import type { Viewport } from './Manuscript'
import type { Chapter, Work } from './native'
import { proseFonts, type FontFace } from './proseStyle'

// One local preference per project. Store only the active edge, never a
// selection that the author's first keystroke could silently replace.
const key = (projectId: string) => 'vss.writer.caret.v1.' + projectId
const disabled = 'off'

export function writingPositionEnabled(projectId: string): boolean {
  try { return localStorage.getItem(key(projectId)) !== disabled }
  catch { return false }
}

export function setWritingPositionEnabled(projectId: string, enabled: boolean): boolean {
  try {
    if (enabled) localStorage.removeItem(key(projectId))
    else localStorage.setItem(key(projectId), disabled)
    return true
  } catch { return false }
}

function validCaret(text: string, caret: number) {
  return Number.isSafeInteger(caret) && caret >= 0 && caret <= text.length &&
    !(caret && text.charCodeAt(caret - 1) >= 0xd800 && text.charCodeAt(caret - 1) <= 0xdbff &&
      text.charCodeAt(caret) >= 0xdc00 && text.charCodeAt(caret) <= 0xdfff)
}

export function rememberWritingPosition(projectId: string, work: Work, chapter: Chapter, view: Viewport, height: number) {
  if (chapter.archived || !writingPositionEnabled(projectId)) return
  const text = editorText(chapter.text)
  const caret = view.direction === 'backward' ? view.start : view.end
  if (!validCaret(text, caret) || !height || !view.width) return
  const face = (Object.keys(proseFonts) as FontFace[]).find(name => proseFonts[name] === view.fontFamily)
  try {
    localStorage.setItem(key(projectId), JSON.stringify({
      workId: work.id, documentId: work.documentId, chapterId: chapter.id, revision: work.revision,
      length: text.length, caret, height, width: view.width, top: view.top,
      face: face ?? 'sans', size: parseFloat(view.fontSize), lineHeight: view.lineHeight,
    }))
  } catch { /* A local preference must never block a save or a close. */ }
}

export function lastWritingPosition(projectId: string, work: Work, chapter: Chapter): { view: Viewport; height: number } | undefined {
  try {
    const raw = localStorage.getItem(key(projectId))
    if (!raw || raw === disabled || raw.length > 1024 || chapter.archived) return
    const data = JSON.parse(raw)
    if (!data || data.workId !== work.id || data.documentId !== work.documentId ||
        data.chapterId !== chapter.id || data.revision !== work.revision) return
    const text = editorText(chapter.text)
    const { caret, width, height, top, size, lineHeight, face } = data
    if (data.length !== text.length || !validCaret(text, caret) ||
        ![width, height].every(n => Number.isSafeInteger(n) && n > 0 && n <= 65536) ||
        !Number.isFinite(top) || top < 0 || top > 33554432 ||
        !Number.isInteger(size) || size < 14 || size > 30 ||
        !Number.isFinite(lineHeight) || lineHeight < size || lineHeight > 3 * size ||
        (face !== 'sans' && face !== 'serif' && face !== 'mono')) return
    return { height, view: {
      start: caret, end: caret, direction: 'none', top, width,
      fontSize: size + 'px', fontFamily: proseFonts[face as FontFace], lineHeight,
    } }
  } catch { return }
}
