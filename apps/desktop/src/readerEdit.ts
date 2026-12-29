import { isCaretBoundary } from './lineLocation'
import { editorText } from './lineEndings'
import type { Chapter, Project, Work } from './native'

export interface ReaderLocation {
  chapter: Chapter
  start: number
  end: number
}

export const readingChanged = '阅读内容已变化，请核对最新正文后重新选择。'

// A pending save can advance the local revision before the native refresh.
// Compare against the now-saved active work, but never retarget a changed
// passage, an archived chapter, or a different same-titled document.
export function verifyReaderLocation(project: Project, fresh: Project, selected: Work, target: ReaderLocation,
  current: {projectId: string; work: Work; chapterId: string} | undefined) {
  if (!current || current.projectId !== project.id || fresh?.id !== project.id || fresh.path !== project.path ||
      fresh.drafts?.length || fresh.creativeDrafts?.length || !Array.isArray(fresh.works)) throw new Error(readingChanged)
  const verify = (work: Work, chapter: Chapter | undefined) => {
    const matches = fresh.works.filter(item => item.documentId === work.documentId)
    const disk = matches[0]
    const chapters = disk?.chapters.filter(c => c.id === chapter?.id)
    const found = chapters?.[0]
    if (matches.length !== 1 || !chapter || chapter.archived || disk.id !== work.id ||
        disk.revision !== work.revision || disk.title !== work.title || chapters?.length !== 1 ||
        found?.archived || found?.text !== chapter.text || found.title !== chapter.title) throw new Error(readingChanged)
  }
  verify(current.work, current.work.chapters.find(c => c.id === current.chapterId))
  const active = current.work.documentId === selected.documentId ? current.work : selected
  if (active.id !== selected.id || active.revision < selected.revision) throw new Error(readingChanged)
  verify(active, target.chapter)
  const text = editorText(target.chapter.text)
  if (target.start > target.end || !isCaretBoundary(text,target.start) || !isCaretBoundary(text,target.end))
    throw new Error(readingChanged)
}
