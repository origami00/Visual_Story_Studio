import { invoke } from '@tauri-apps/api/core'

export interface WorkSummary {
  id: string
  documentId: string | null
  title: string
  description: string
  workType: string
  archived: boolean
  archivedAt: number | null
  updatedAt: number
  chapterCount: number | null
  characterCount: number | null
}

export function descriptionError(text: string): string {
  if (/[\p{Cc}\p{Cs}]/u.test(text.replace(/[\r\n\t]/g, ''))) return '作品简介含有无效字符。'
  return Array.from(text).length > 2000 ? '作品简介最多可输入 2000 个字符。' : ''
}

export const worksApi = {
  list: (projectId: string, query = '') => invoke<WorkSummary[]>('list_works', { projectId, query }),
  update: (projectId: string, workId: string, expectedUpdatedAt: number, commandId: string, name: string, description: string) =>
    invoke<WorkSummary>('update_work', { projectId, workId, expectedUpdatedAt, commandId, name, description }),
  setArchived: (projectId: string, workId: string, expectedUpdatedAt: number, commandId: string, archived: boolean) =>
    invoke<WorkSummary>('set_work_archived', { projectId, workId, expectedUpdatedAt, commandId, archived }),
}
