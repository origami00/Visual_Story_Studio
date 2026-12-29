import { editorText } from './lineEndings'
import { captureViewport, type Viewport } from './Manuscript'
import type { Chapter, Project, Work } from './native'

export type SearchViewport = Viewport & { pane?: string }

export interface SearchOrigin {
  projectId: string
  workId: string
  documentId: string
  chapterId: string
  position?: { viewport: SearchViewport; fingerprint: Promise<Uint8Array | undefined> }
}

// Keep only the digest of the complete LF view, never a second manuscript or
// a quote to search for. Changes to a different chapter can bump Work.revision.
async function fingerprint(text: string) {
  try {
    return new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text)))
  } catch {
    // A missing secure context must not stop the writer opening the chapter.
    return undefined
  }
}

export function captureSearchOrigin(projectId: string, work: Work, chapter: Chapter, view: number,
  field: HTMLTextAreaElement | null): SearchOrigin {
  const origin: SearchOrigin = { projectId, workId: work.id, documentId: work.documentId, chapterId: chapter.id }
  if (field?.isConnected && field.clientWidth && field.dataset.document === chapter.id &&
      field.dataset.view === String(view) && field.value === editorText(chapter.text)) {
    const pane = field.closest<HTMLElement>('[data-pane]')?.dataset.pane
    origin.position = { viewport: { ...captureViewport(field), pane }, fingerprint: fingerprint(field.value) }
  }
  return origin
}

// Both the View command and the dialog's native origin link pass this gate.
// Undefined means there was no visible editor. Null discards an obsolete
// selection (including the one that the pane itself remembers for this ID).
export async function verifySearchOrigin(project: Project, origin: SearchOrigin): Promise<SearchViewport | null | undefined> {
  const work = project.works.find(row => row.documentId === origin.documentId)
  const chapter = work?.chapters.find(row => row.id === origin.chapterId && !row.archived)
  if (project.id !== origin.projectId || work?.id !== origin.workId || !chapter)
    throw new Error('搜索前的文稿或章节已不可用，请从目录重新选择。')
  if (!origin.position) return
  const { viewport, fingerprint: saved } = origin.position
  const text = editorText(chapter.text)
  const { start, end } = viewport
  if (start < 0 || end < start || end > text.length ||
      /[\uDC00-\uDFFF]/.test(text.charAt(start)) || /[\uDC00-\uDFFF]/.test(text.charAt(end))) return null
  const [before, now] = await Promise.all([saved, fingerprint(text)])
  return before && now && before.every((byte, i) => byte === now[i]) ? viewport : null
}
