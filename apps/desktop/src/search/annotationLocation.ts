import type { Work } from '../native'
import type { Annotation } from '../reader/annotationApi'
import { destination } from '../reader/destinations'
import type { SearchNavigationTarget } from './navigation'

/** Search offsets belong to the stored note or quote. Only a live, verified
 * anchor may supply a selection in the manuscript itself. */
export function annotationLocation(projectId: string, work: Work, target: SearchNavigationTarget, rows: Annotation[]) {
  const { context } = target
  const matches = rows.filter(row => row.id === target.id)
  const row = matches[0]
  if (projectId !== target.projectId || target.kind !== 'comment' || target.occurrence != null ||
      work.documentId !== context.documentId || work.id !== context.workId || work.revision !== context.documentRevision ||
      matches.length !== 1 || row.version !== target.revision || row.status === 'dismissed' ||
      row.chapterId !== context.chapterId)
    throw new Error('批注、书签或所属文档已变化，请重新搜索。')
  const chapter = work.chapters.find(c => c.id === row.chapterId)
  if (!chapter || chapter.archived || row.archived)
    throw new Error('标记所属章节已隐藏或归档，请先恢复该章。')
  const active = destination(chapter, row)
  if (row.start !== null && !active) throw new Error('无法核对标记对应的正文，请重新搜索。')
  return {
    projectId, workId: work.id, documentId: work.documentId, chapterId: chapter.id,
    selection: active && { start: active.start, end: active.start + active.quote.length },
    initial: { rows, selectedId: row.id, expectedRevision: work.revision },
  }
}
