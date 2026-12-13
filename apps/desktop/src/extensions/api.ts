import {invoke} from '@tauri-apps/api/core'

type Capability = 'readSavedChapter'
export type Severity = 'advice' | 'warning'
export type Rule = {
  id: string
  label: string
  severity: Severity
} & ({kind: 'literal'; needle: string} | {kind: 'maxLineLength'; characters: number} | {kind:'terminology';preferred:string;variants:string[];matchMode:'literal'|'word'} | {kind:'pairedPunctuation';pairs:{open:string;close:string}[];acrossLines:boolean})

export type Manifest = {
  contractVersion: number
  extensionId: string
  version: string
  hostRequirement: string
  name: string
  publisher: string
  description: string
  capabilities: Capability[]
  action: {kind: 'review'; rules: Rule[]} | {
    kind: 'formatPreview'
    heading: 'none' | 'plain' | 'markdown'
    normalizeLineEndings: boolean
  }
}

export type InstalledExtension = {
  manifest: Manifest
  manifestSha256: string
  enabled: boolean
  compatible: boolean
}

export type Catalog = {revision: number; entries: InstalledExtension[]}
export type Selection = Pick<InstalledExtension, 'manifest' | 'manifestSha256'> & {
  selection: string
  fileName: string
}

type Identity = {extensionId: string; manifestSha256: string}
export type Edit = Identity & (
  {kind: 'setEnabled'; enabled: boolean; approvedCapabilities: Capability[]} | {kind: 'remove'}
)
export type ChapterContext = {
  projectId: string
  documentId: string
  chapterId: string
  documentRevision: number
}
export type Finding = {
  id:string
  start:number
  end:number
  text:string
  message?:string
  suggestion?:string
  ruleId: string
  label: string
  severity: Severity
  line: number
  column: number
  characters: number
  excerpt: string
}
export type Preview = Identity & ChapterContext & {
  chapterTitle: string
  textSha256:string
  output: {kind: 'review'; findings: Finding[]; truncated: boolean} | {kind: 'formatted'; text: string}
}

export type ReviewLocation=ChapterContext&Identity&{textSha256:string;findingId:string;start:number;end:number;text:string}
export const extensions = {
  list: () => invoke<Catalog>('extension_list'),
  inspect: () => invoke<Selection | null>('extension_inspect'),
  release: (token: string) => invoke<void>('extension_release', {token}),
  install: (choice: Selection, expectedRevision: number, commandId: string) =>
    invoke<Catalog>('extension_install', {
      token: choice.selection, manifestSha256: choice.manifestSha256, expectedRevision, commandId,
    }),
  change: (edit: Edit, expectedRevision: number, commandId: string) =>
    invoke<Catalog>('extension_change', {request: {edit, expectedRevision, commandId}}),
  preview: (chapter: ChapterContext, entry: InstalledExtension, registryRevision: number) =>
    invoke<Preview>('extension_preview', {request: {
      ...chapter, registryRevision,
      extensionId: entry.manifest.extensionId,
      manifestSha256: entry.manifestSha256,
    }}),
}

const messages: Record<string, string> = {
  EXTENSION_INVALID: '声明文件无效。请选择受支持版本 1 或 2 的 .vss-extension.json 文件。',
  EXTENSION_INCOMPATIBLE: '此扩展与当前 VSS 版本不兼容。',
  EXTENSION_SELECTION_EXPIRED: '文件选择已过期。请取消后重新选取。',
  EXTENSION_CONFLICT: '扩展列表已变化。请刷新后重新确认。',
  EXTENSION_NOT_FOUND: '此扩展已移除。请刷新扩展列表。',
  EXTENSION_BUSY: '扩展设置正在使用中，请稍后重试。',
  EXTENSION_PERMISSION_DENIED: '请先查看权限并启用扩展。',
  EXTENSION_DOCUMENT_CHANGED: '章节或保存版本已变化。请刷新到当前正文后重试。',
  EXTENSION_INPUT_TOO_LARGE: '章节超过 2 MiB，扩展无法预览。',
  EXTENSION_STORAGE_INVALID: '本地扩展设置无法通过校验。',
  EXTENSION_STORAGE_UNAVAILABLE: '无法读取或写入本地扩展设置。',
  EXTENSION_VERSION_EXISTS: '新声明的版本必须高于已安装版本。',
  EXTENSION_STORAGE_LIMIT: '扩展已达到本地安装上限。',
}

export function extensionError(error: unknown): string {
  const code = error instanceof Error ? error.message : typeof error === 'string' ? error : ''
  return messages[code] ?? '操作未完成。请检查当前扩展状态后重试。'
}
