import { invoke } from '@tauri-apps/api/core'
import type { Work } from './native'

export interface HistoryEntry {
  id: string
  kind: 'automatic' | 'manual' | 'structure' | 'pre_restore' | 'post_restore'
  name: string
  note: string
  chapterTitle: string
  createdAt: number
  revision: number
  chars: number
  source: string
  markNo?: number
  edits?: HistoryEntry[]
}
export interface RecoveryDraft {
  id: string
  documentId: string
  chapterId: string
  text: string
  baseRevision: number
  createdAt: number
  hash: string
  canRestore: boolean
}
export type DraftAction = 'recover' | 'disk' | 'copy'
export interface StructuralChange {
  operationId: string
  chapterId: string
  name: string
  redo: boolean
}
interface Request {
  projectId: string
  documentId: string
  chapterId: string
  expectedRevision: number
  commandId: string
}

// Bounded, in-memory round-trip timings. No titles, identifiers or text enter
// the Performance timeline. A duration includes native queueing and SQLite.
export async function measuredInvoke<T>(command: string, args: Record<string, unknown>): Promise<T> {
  const start = performance.now()
  try {
    return await invoke<T>(command, args)
  } finally {
    const label = 'vss:' + command
    if (performance.getEntriesByName(label, 'measure').length >= 64) performance.clearMeasures(label)
    performance.measure(label, { start })
  }
}

export const historyApi = {
  list: (projectId: string, documentId: string, chapterId: string) =>
    measuredInvoke<HistoryEntry[]>('history_list', { projectId, documentId, chapterId }),
  preview: (projectId: string, documentId: string, chapterId: string, id: string) =>
    measuredInvoke<string>('history_preview', { projectId, documentId, chapterId, id }),
  name: (request: Request, name: string, note: string) =>
    measuredInvoke<string>('name_version', { request, name, note }),
  star: ({projectId,...request}:Request, snapshotId:string, knownMark:number) =>
    measuredInvoke<void>('star_version', {projectId,request:{...request,snapshotId,knownMark}}),
  restore: (request: Request, id: string, preview: string) =>
    measuredInvoke<Work>('restore_version', { request, id, preview }),
  stage: (request: Request, text: string) =>
    measuredInvoke<void>('stage_checkpoint', { request: { ...request, text } }),
  resolve: (projectId: string, draft: RecoveryDraft, expectedRevision: number, action: DraftAction, commandId: string) =>
    measuredInvoke<Work>('resolve_draft', { projectId, request: {
      documentId: draft.documentId, chapterId: draft.chapterId, checkpointId: draft.id,
      expectedRevision, hash: draft.hash, action, commandId,
    } }),
  candidate: (projectId: string, documentId: string) =>
    measuredInvoke<StructuralChange | null>('undo_candidate', { projectId, documentId }),
  undo: (projectId: string, documentId: string, expectedRevision: number, operationId: string, commandId: string) =>
    measuredInvoke<{work: Work; selectedId: string}>('undo_structure',
      { projectId, documentId, expectedRevision, operationId, commandId }),
}
