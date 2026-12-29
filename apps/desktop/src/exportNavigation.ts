import type { Autosave } from './autosave'
import { editorText } from './lineEndings'
import type { Project, Work } from './native'
import { verifyReaderLocation, type ReaderLocation } from './readerEdit'

export interface ExportSource {
  project: Project
  work: Work
  chapterId: string
  view: number
}

// Export already flushed the editor. A difference is tied to that exact
// revision, so a new edit must invalidate it, never trigger another flush.
export function cleanExportSource({ project, work, chapterId, view }: ExportSource,
  saver: Pick<Autosave, 'state' | 'awaitingExitDecision'> | null,
  area: Pick<HTMLTextAreaElement, 'dataset' | 'value'> | null) {
  const chapter = work.chapters.find(c => c.id === chapterId && !c.archived)
  return !!chapter && !project.drafts?.length && !project.creativeDrafts?.length &&
    saver?.state.status === 'clean' && !saver.awaitingExitDecision && saver.state.revision === work.revision &&
    (!area || area.dataset.document === chapterId && area.dataset.view === String(view) &&
      area.value === editorText(chapter.text))
}

function matchesSource({ project, work, chapterId }: ExportSource, fresh: Project, target: ReaderLocation) {
  if (fresh.title !== project.title || !Array.isArray(fresh.drafts) || !Array.isArray(fresh.creativeDrafts) ||
      !Array.isArray(fresh.manuscriptDocuments) || !Array.isArray(fresh.scripts) ||
      fresh.scripts.some(doc => doc.documentId === work.documentId)) return false
  // Work titles and document titles are independent. An archived document
  // can remain in works but is absent from the active manuscript catalog.
  const docs = fresh.manuscriptDocuments.filter(doc => doc.documentId === work.documentId)
  if (docs.length !== 1 || docs[0].kind !== 'novel' || docs[0].workId !== work.id) return false
  verifyReaderLocation(project, fresh, work, target, { projectId: project.id, work, chapterId })
  // A change in an earlier chapter can move the byte offset even when both
  // the current and destination chapters still match. Compare raw EOLs too.
  const disk = fresh.works.find(w => w.documentId === work.documentId)!
  if (disk.sectioned !== work.sectioned || disk.chapters.length !== work.chapters.length) return false
  return work.chapters.every((chapter, i) => {
    const other = disk.chapters[i]
    return chapter.id === other.id && chapter.archived === other.archived &&
      chapter.title === other.title && chapter.text === other.text
  })
}

export async function navigateExport(source: ExportSource, target: ReaderLocation, current: () => boolean,
  refresh: (projectId: string) => Promise<Project>, activate: (chapterId: string) => void): Promise<boolean> {
  const { chapter, start, end } = target
  try {
    if (!current()) return false
    const fresh = await refresh(source.project.id)
    if (!current() || target.chapter !== chapter || target.start !== start || target.end !== end ||
        !matchesSource(source, fresh, target)) return false
  } catch {
    // The dialog owns errors and retries. Never install an unverified reply.
    return false
  }
  activate(chapter.id)
  return true
}
