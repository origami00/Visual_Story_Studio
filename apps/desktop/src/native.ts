import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { CreativeDraft } from './creativeRecovery'
import { measuredInvoke, type RecoveryDraft } from './historyApi'

export interface ProjectSummary {
  id: string
  title: string
  path: string
}

export interface Chapter {
  id: string
  title: string
  text: string
  archived: boolean
  updatedAt: number
}

export type ChapterAction =
  | {kind: 'create'; title: string}
  | {kind: 'rename'; title: string}
  | {kind: 'move'; index: number}
  | {kind: 'archive'}
  | {kind: 'restore'}
  | {kind: 'split'; title: string; offset: number}
  | {kind: 'merge'}
export type ChapterDialogKind = Exclude<ChapterAction['kind'], 'move'>
export interface Work {
  id: string
  documentId: string
  title: string
  chapters: Chapter[]
  sectioned: boolean
  revision: number
  updatedAt: number
}
export interface Project extends ProjectSummary {
  works: Work[]
  scripts?: {documentId:string;workId:string;title:string;kind:'screenplay'}[]
  manuscriptDocuments?: {documentId:string;workId:string;title:string;kind:'novel'}[]
  drafts?: RecoveryDraft[]
  creativeDrafts?: CreativeDraft[]
}
export interface UpgradeInfo {
  token: string; projectId: string; title: string; path: string; from: number; to: number; bytes: number
}
export interface UpgradeResult {
  project: Project; from: number; to: number; backupPath: string
}
export interface ReplaceTarget {
  chapterId: string
  sha256: string
  /** Number of replacements, including when fewer than all matches were selected. */
  count: number
  selection?: { mode: 'include' | 'exclude'; total: number; ordinals: number[] }
}
export interface ReplaceRequest {
  workId: string; documentId: string; expectedRevision: number; commandId: string
  query: string; replacement: string; targets: ReplaceTarget[]
}
export interface Choice { selection: string; name: string; path: string }

const explanations: Record<string, string> = {
  RECOVERY_COPY_STALE: '保全来源、登记或所选文本已变化。请重新读取本机记录并核验副本。',
  RECOVERY_COPY_INVALID: '保全副本或只读文本校验未通过。请保留原项目、日志及完整副本。',
  RECOVERY_TEXT_BUDGET: '选中正文超过只读检查预算，完整内容仍保留在副本中。',

  WORK_UPDATED_CONFLICT: '作品信息已变更，请重新载入作品中心后再试。',
  MERGE_TARGET_MISMATCH: '当前文稿身份已变化，请保留草案并重新打开。',
  MERGE_PENDING: '合并结果尚待确认，请重试原操作或保留草案后退出。',
  MERGE_LINEAGE_UNCONFIRMED: '请核对共同基线、输入版本和已记录的派生关系，并明确确认谱系。',
  MERGE_PREVIEW_REQUIRED: '请先完成冲突选择并预览完整合并结果，再确认保存。',
  MERGE_PREVIEW_INVALID: '合并预览校验失败，请保留草案并重新打开。',
  MERGE_RECEIPT_INVALID: '合并保存回执不匹配，请保留草案并重试。',
  MERGE_UNRESOLVED: '还有冲突未解决，请逐段选择后再预览。',
  MERGE_INVALID: '合并信息不完整或已失效，请保留草案并重新选择版本。',
  MERGE_BUDGET_EXCEEDED: '合并文本过大，请选择较小章节；已有版本已保留。',
  RECOVERY_INVALID: '恢复缓冲完整性校验失败，原记录已保留。请备份完整项目目录。',
  RECOVERY_PENDING: '请先处理此目标已有的恢复草稿，再继续编辑。',
  RECOVERY_NOT_FOUND: '这份恢复草稿已处理或不可用，请重新打开项目核对。',
  ASSEMBLY_INVALID: '组稿引用与已保存的正文不符，请保留项目并核对来源。',
  NO_CHANGES: '当前编排与保存版本一致。',
  VARIANT_UNSUPPORTED: '当前正文变体包含无法完整读取的结构，已停止写入。请保留原项目。',
  READ_ONLY: '此稿是只读引用，请先选择复制后编辑。',
  INVALID_RECEIPT: '保存回执与当前变体不匹配，请保留输入并重试。',
  INVALID_SCRIPT: '剧本文档或元素格式无效，已停止写入。',
  SCRIPT_LINK_INVALID: '剧本与故事节点或来源版本的关联无法核对，已停止操作。',
  INVALID_SOURCE: '无法核对正文来源，已保留当前输入。',
  INVALID_CHARACTER: '人物关联尚不可用，请保留稿件并核对人物。',
  DOCUMENT_UNSUPPORTED: '项目包含当前版本无法完整读取的文档，已停止操作。请保留原项目。',
  COMMAND_PERMISSION_DENIED: '无法确认此项目的写入权限。请保留草稿，核对项目目录。',
  COMMAND_INVALID: '此操作无法执行。请核对章名、位置，并至少保留一个可写章节。',
  MIGRATION_SQL_FAILED: '写入失败。请确认项目可写且磁盘空间充足，再重试。',
  MIGRATION_COMMIT_UNKNOWN: '无法确认上次写入结果。重试将先核对保存记录。',
  TARGET_NOT_FOUND: '当前项目中找不到原始文档。请先另存输入内容。',
  PROJECT_BUSY: '项目正被占用，请稍后重试。',
  REVISION_CONFLICT: '磁盘上的版本已变化。请先另存当前正文，再打开项目对照。',
  IDEMPOTENCY_KEY_REUSED: '保存记录冲突，已停止写入。请先另存当前正文。',
  HISTORY_PACK_UNSUPPORTED: '所选检查点的快照格式尚未支持。原始记录保留，请选择已支持的正文、变体、剧本或组稿版本。',
  HISTORY_PACK_INVALID: '历史归档副本的内容、摘要或关系校验未通过。请保留原文件与原项目。',
  HISTORY_PACK_STALE: '归档来源、预览或所选文件已变化，请重新核验并预览。',
  HISTORY_PACK_BUDGET: '历史包超过当前读取预算，请缩小所选范围；原有历史全部保留。',
  HISTORY_PACK_CANCELLED: '历史归档任务已取消；项目内历史保持原样。',
  HISTORY_PACK_CONFIRMATION_REQUIRED: '请先核对归档范围，并明确确认另存副本。',
  HISTORY_INVALID: '历史记录校验失败。原稿已保留，请先备份完整项目目录。',
  HISTORY_NOT_FOUND: '这条记录不属于当前章节或已不可用。请重新打开历史核对。',
}
export function explain(error: unknown): string {
  const message = error instanceof Error ? error.message : String(error)
  if (Object.hasOwn(explanations, message)) return explanations[message]
  return /[\u3400-\u9fff]/u.test(message) ? message : '无法连接到桌面服务。请保留当前输入，再试一次。'
}

// No path passed from script grants file access. Rust owns selections and project identities.
export const native = {
  upgradeInfo: (projectId:string) => invoke<UpgradeInfo>('prepare_upgrade', {projectId}),
  upgrade: (token:string) => invoke<UpgradeResult>('apply_upgrade', {token}),
  cancelUpgrade: (token:string) => invoke<void>('cancel_upgrade', {token}),
  refreshProject: (projectId:string) => invoke<Project>('refresh_project', {projectId}),
  list: () => invoke<ProjectSummary[]>('list_projects'),
  pick: () => invoke<Choice | null>('select_directory'),
  cancel: (selection: string) => invoke<void>('release_directory', { selection }),
  create: (selection: string, name: string) => invoke<Project>('create_project', { selection, name }),
  open: () => invoke<Project | null>('open_project'),
  recent: (id: string) => invoke<Project>('open_recent', { id }),
  close: (projectId: string) => invoke<void>('close_project', { projectId }),
  newWork: (projectId: string, name: string, commandId: string) =>
    invoke<Work>('create_work', { projectId, name, commandId }),
  save: (projectId: string, documentId: string, chapterId: string, text: string, expectedRevision: number, commandId: string) =>
    measuredInvoke<number>('save_document', { request: { projectId, documentId, chapterId, expectedRevision, text, commandId } }),
  checkReceipt: (projectId: string, documentId: string, chapterId: string, text: string, expectedRevision: number, commandId: string, previous: string) =>
    invoke<boolean>('check_document_save', { request: { projectId, documentId, chapterId, expectedRevision, text, commandId }, previous }),
  editChapters: (projectId: string, documentId: string, expectedRevision: number, chapterId: string, action: ChapterAction, commandId: string) =>
    invoke<{work: Work; selectedId: string}>('edit_chapters', {projectId, documentId, expectedRevision, chapterId, action, commandId}),
  replaceChapters: (projectId: string, request: ReplaceRequest) =>
    invoke<Work>('replace_chapters', { projectId, request }),
  export: (title: string, text: string) => invoke<string | null>('export_draft', { title, text }),
  requestExit: () => invoke<void>('request_exit'),
  closeReady: () => invoke<void>('confirm_close'),
  async protectWindow(request: () => void) {
    const remove = await listen('vss:close-requested', request)
    try {
      await invoke('mark_editor_ready')
      return remove
    } catch (error) {
      remove()
      throw error
    }
  },
}
