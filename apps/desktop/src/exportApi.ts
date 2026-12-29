import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { explain } from './native'

// No body, filesystem path, or project credentials cross this boundary on write.
// Only the active native project and an OS-originated directory token grant access.
export type ExportFormat = 'txt' | 'markdown' | 'docx' | 'html' | 'epub' | 'pdf'
export interface ExportOptions {
  format: ExportFormat
  split: boolean
  includeWork: boolean
  includeChapter: boolean
  separation: 'none' | 'blank' | 'rule' | 'page' | 'verbatim'
  indent: boolean
  lineEnding: 'original' | 'lf' | 'crlf'
  bom: boolean
  fileStem: string
}
export interface ExportRequest {
  projectId: string
  workId: string
  documentId: string
  revision: number
  chapterIds: string[]
  assemblySourceHash?: string
  options: ExportOptions
}
// UTF-8 bytes of all selected bodies in output order. The source hash also
// binds document identity, revision and chapter metadata.
export interface VerbatimDigest { bytes: number; sha256: string }
export interface ExportDifference {
  kind: 'changed' | 'existingShorter' | 'existingLonger'
  byteOffset: number
  chapterId: string
  page: number
  pageStartByte: number
  line: number
  column: number
}
export interface ExportPreview {
  files: string[]
  group: string | null
  sample: string
  truncated: boolean
  sourceHash: string
  verbatim?: VerbatimDigest
  difference?: ExportDifference
  chapters: number
  items: ExportItem[]
  characters: number
  existingDigest: string | null
  conflict: boolean
}
export interface ExportItem { chapterId: string; title: string; characters: number }
export interface ReviewCursor { sourceHash: string; chapterId: string; page: number | null }
export interface ReviewPage {
  sourceHash: string
  chapterId: string
  order: number
  page: number
  pages: number
  text: string
}
export interface ExportFolder { token: string; path: string }
export interface ExportProgress { jobId: string; completed: number; total: number; message: string }
export interface ExportResult {
  jobId: string
  path: string
  recoveryPath: string | null
  count: number
  bytes: number
  sourceHash: string
  verbatim?: VerbatimDigest
}

async function call<T>(name: string, args?: Record<string,unknown>): Promise<T> {
  try { return await invoke<T>(name, args) }
  catch (err) { throw new Error(explain(err)) }
}

export const exportApi = {
  choose: () => call<ExportFolder | null>('choose_export_directory'),
  release: (token: string) => call<void>('release_export_directory', {token}),
  preview: (request: ExportRequest, token: string | null) =>
    call<ExportPreview>('preview_export', {request, token}),
  review: (request: ExportRequest, review: ReviewCursor) =>
    call<ReviewPage>('preview_export', { request, token: null, review }),
  write: (request: ExportRequest, token: string, sourceHash: string, replaceDigest: string | null, jobId: string) =>
    call<ExportResult>('write_export', {input: {request, token, sourceHash, replaceDigest, jobId}}),
  cancel: (jobId: string) => call<boolean>('cancel_export', {jobId}),
  reveal: (jobId: string) => call<void>('reveal_export', {jobId}),
  listen: (cb: (p: ExportProgress) => void) => listen<ExportProgress>('vss:export-progress', e => cb(e.payload)),
}
