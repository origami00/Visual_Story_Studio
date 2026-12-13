import { invoke } from '@tauri-apps/api/core'
import type { ProjectSummary } from '../native'

export type Registry = { projects: ProjectSummary[]; invalidCount: number }
type StorageStats = { schemaVersion: number; totalBytes: number; databaseBytes: number; fileCount: number; skippedCount: number }
type Issue = 'missing' | 'inaccessible' | 'identityMismatch' | 'invalidPackage' | 'verificationFailed'
export type Report = { projectId: string; message: string; truncated: boolean } & (
  ({ status: 'ok' | 'partial' } & StorageStats) |
  ({ status: Issue } & { [K in keyof StorageStats]: null })
)

const idPattern = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/
const count = (value: number) => Number.isSafeInteger(value) && value >= 0
const issues: readonly Issue[] = ['missing', 'inaccessible', 'identityMismatch', 'invalidPackage', 'verificationFailed']

export async function listRegisteredProjects() {
  const data = await invoke<Registry>('list_registered_projects')
  if (!data || !Array.isArray(data.projects) || !count(data.invalidCount) ||
    data.projects.some(p => !p || !idPattern.test(p.id) || typeof p.path !== 'string' || !p.path ||
      typeof p.title !== 'string' || !p.title.trim()) ||
    new Set(data.projects.map(p => p.id)).size !== data.projects.length)
    throw new Error('本机登记清单不完整，请刷新重试。')
  return data
}

export async function diagnoseProject(projectId: string) {
  if (!idPattern.test(projectId)) throw new Error('请重新选择要诊断的本机项目。')
  const r = await invoke<Report>('diagnose_project', { projectId })
  const invalid = new Error('诊断结果与当前项目不符或数据不完整，请重新检查。')
  if (!r || r.projectId !== projectId || typeof r.message !== 'string' || typeof r.truncated !== 'boolean')
    throw invalid
  if (r.status === 'ok' || r.status === 'partial') {
    if (![r.schemaVersion, r.fileCount, r.skippedCount, r.totalBytes, r.databaseBytes].every(count) ||
      !r.schemaVersion || !r.fileCount || !r.databaseBytes || r.databaseBytes > r.totalBytes ||
      (r.status === 'ok' && (r.truncated || r.skippedCount))) throw invalid
  } else if (!issues.includes(r.status) || r.truncated ||
    [r.schemaVersion, r.fileCount, r.skippedCount, r.totalBytes, r.databaseBytes].some(n => n !== null)) {
    throw invalid
  }
  return r
}
