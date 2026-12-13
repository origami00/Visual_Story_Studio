import type { Chapter, Project, Work } from './native'

// The project key holds its last work ID. Each work keeps its own chapter ID.
function key(...ids: string[]) {
  return 'vss.writer.position.v1.' + JSON.stringify(ids)
}

function readId(...ids: string[]): string | null {
  try { return localStorage.getItem(key(...ids)) }
  catch { return null }
}

export function rememberChapter(projectId: string, workId: string, chapterId: string): void {
  try {
    localStorage.setItem(key(projectId, workId), chapterId)
    localStorage.setItem(key(projectId), workId)
  } catch { /* Preferences must never prevent switching chapters. */ }
}

export function lastWork(project: Project): Work | null {
  const id = readId(project.id)
  return project.works.find(work => work.documentId === id) ?? project.works.find(work => work.id === id) ?? project.works[0] ?? null
}

export function lastChapter(projectId: string, work: Work): Chapter {
  const id = readId(projectId, work.documentId) ?? readId(projectId, work.id)
  let recent: Chapter | undefined
  for (const chapter of work.chapters) {
    if (chapter.archived) continue
    if (chapter.id === id) return chapter
    if (!recent || chapter.updatedAt > recent.updatedAt) recent = chapter
  }
  if (!recent) throw new Error('作品中没有可用的章节。')
  return recent
}
