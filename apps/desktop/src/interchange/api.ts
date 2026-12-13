import {invoke} from '@tauri-apps/api/core'
import type {FidelityReport} from './fidelity'
import type {ScriptSnapshot} from '../screenplay/session'

export type Format = 'fountain' | 'fdx'
export type Source = {format: Format; fileName: string; sha256: string}
export type ImportPreview = {
  token: string
  source: Source
  suggestedTitle: string
  paragraphCount: number
  sceneCount: number
  sample: {kind: string; text: string}[]
  warnings: string[]
}
export type ExportContext = {projectId: string; workId: string; documentId: string; revision: number}
export type ExportPreview = {token: string; fileName: string; sample: string; truncated: boolean; warnings: string[]; sourceSha256:string; fidelity:FidelityReport}

export const interchange = {
  inspect: (projectId: string) => invoke<ImportPreview | null>('inspect_screenplay_exchange', {projectId}),
  import: (projectId: string, workId: string, preview: ImportPreview, title: string, commandId: string) =>
    invoke<ScriptSnapshot>('import_screenplay_exchange', {request: {
      projectId, workId, token: preview.token, sourceSha256: preview.source.sha256, title, commandId,
    }}),
  preview: (context: ExportContext, format: Format) =>
    invoke<ExportPreview>('preview_screenplay_exchange', {request: {...context, format}}),
  publish: (projectId: string, token: string) =>
    invoke<string | null>('publish_screenplay_exchange', {projectId, token}),
  release: (token: string) => invoke<void>('release_screenplay_exchange', {token}),
}

const errors: Record<string, string> = {
  INTERCHANGE_INVALID: '文件结构无效或没有可交换的剧本文字。',
  INTERCHANGE_UNSUPPORTED: '不能读取此种文档或结构。请选择支持的 Fountain 或 Final Draft 剧本。',
  INTERCHANGE_ENCODING: '请选择使用 UTF-8 保存的剧本文件。',
  INTERCHANGE_LIMIT: '文件过大或结构过于复杂。一次支持 4 MiB 的源文件和最多 40,000 段剧本文字。',
  INTERCHANGE_PREVIEW_EXPIRED: '预览已失效，请重新预览。',
  INTERCHANGE_CHANGED: '原稿保存版本或来源已变化，请重新预览。',
  INTERCHANGE_PENDING_DRAFT: '请先处理当前剧本的恢复草稿，再进行交换。',
  INTERCHANGE_BUSY: '交换工具正在使用，请稍后重试。',
  INTERCHANGE_IO: '无法安全读取或写入文件，请检查已选择的本地位置。',
  IDEMPOTENCY_KEY_REUSED: '此确认已使用。请刷新文稿列表检查之前的导入结果。',
  TARGET_NOT_FOUND: '找不到活动作品，请重新打开作品。',
}

export function exchangeError(error: unknown): string {
  const raw = error instanceof Error ? error.message : typeof error === 'string' ? error : ''
  return errors[raw] ?? (raw && /[\u4e00-\u9fff]/.test(raw) ? raw : '交换未完成，请检查文件、项目状态或导出位置后重试。')
}
