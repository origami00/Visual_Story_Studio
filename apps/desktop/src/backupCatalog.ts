import type { BackupEntry, BackupReport, BackupSettings, BackupView } from './backupApi'

export const pageSize = 50
export const verification = { verified: '校验通过', failed: '校验失败', unchecked: '尚未校验' }
export type BackupFilters = {
  query: string
  status: BackupEntry['verification'] | ''
  schema: string
  order: 'newest' | 'oldest' | 'largest' | 'smallest'
}
export const allBackups: BackupFilters = { query: '', status: '', schema: '', order: 'newest' }

const identifier = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u
const digest = /^[a-f0-9]{64}$/u
export const validId = (input: unknown) => typeof input === 'string' && identifier.test(input)
export const schemaLabel = (version: number) => String(version).padStart(3, '0')
const pair = (n: number) => String(n).padStart(2, '0')

export function localTime(seconds: number) {
  const d = new Date(seconds * 1000)
  return d.getFullYear() + '-' + pair(d.getMonth() + 1) + '-' + pair(d.getDate()) + ' ' +
    pair(d.getHours()) + ':' + pair(d.getMinutes()) + ':' + pair(d.getSeconds())
}

export function sizeLabel(bytes: number) {
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB', 'PiB']
  let i = 0
  while (bytes >= 1024 && i < units.length - 1) { bytes /= 1024; i++ }
  return bytes.toLocaleString('zh-CN', { maximumFractionDigits: 1 }) + ' ' + units[i]
}

const normalize = (value: string) => value.normalize('NFKC').replaceAll('/', '\\').toLowerCase()
export function filterBackups(entries: readonly BackupEntry[], filters: BackupFilters) {
  const terms = normalize(filters.query).trim().split(/\s+/).filter(Boolean)
  const rows = entries.filter(item => {
    if (filters.status && filters.status !== item.verification) return false
    if (filters.schema && filters.schema !== String(item.schema)) return false
    if (!terms.length) return true
    const text = normalize(item.path) + ' ' + item.id + ' ' + localTime(item.createdAt)
    return terms.every(term => text.includes(term))
  })
  const { order } = filters
  return rows.sort((a, b) => {
    const size = order === 'largest' ? b.bytes - a.bytes : order === 'smallest' ? a.bytes - b.bytes : 0
    const time = order === 'oldest' ? a.createdAt - b.createdAt : b.createdAt - a.createdAt
    return size || time || a.id.localeCompare(b.id)
  })
}

// Display paths can reject a mismatched receipt. Only native folder tokens
// grant authority, and Rust reopens the folder and checks its NTFS identity.
const pathKey = (path: string) => path.replaceAll('/', '\\').replace(/^\\\\\?\\/, '').replace(/\\+$/, '')
export function validFolder(path: unknown): path is string {
  if (typeof path !== 'string' || !path || /[\u0000-\u001f]/u.test(path)) return false
  const local = path.replaceAll('/', '\\').replace(/^\\\\\?\\/, '')
  return /^[a-z]:\\/i.test(local) &&
    !local.slice(3).split('\\').some(name => /[. ]$|[:*"<>?|]/u.test(name))
}
export function checkDestination(path: string, project: string, entries: readonly BackupEntry[]) {
  const target = pathKey(path).toUpperCase()
  const contains = (parent: string) => {
    const key = pathKey(parent).toUpperCase()
    return target === key || target.startsWith(key + '\\')
  }
  if (!validFolder(path) || contains(project) || entries.some(entry => contains(entry.path)))
    throw new Error('请选择原项目及已有备份之外的文件夹。')
}

export function checkSettings(settings: BackupSettings) {
  if (!settings || typeof settings.enabled !== 'boolean' || !Number.isInteger(settings.intervalMinutes) ||
      settings.intervalMinutes < 5 || settings.intervalMinutes > 1440 ||
      !(settings.folder === null && !settings.enabled || validFolder(settings.folder)))
    throw new Error('自动备份设置不完整，请刷新后重试。')
  return settings
}

function reportFields(item: BackupReport, projectId: string) {
  return !!item && item.projectId === projectId && validId(item.id) && validFolder(item.path) &&
    Number.isSafeInteger(item.createdAt) && item.createdAt >= 0 && item.createdAt <= 8.64e12 &&
    Number.isSafeInteger(item.schema) && item.schema >= 4 &&
    Number.isSafeInteger(item.bytes) && item.bytes > 0 && Number.isSafeInteger(item.files) && item.files >= 3
}
export function checkedCatalog(state: BackupView, projectId: string): BackupView {
  if (!state || !Array.isArray(state.entries) || state.entries.length > 10_000 ||
      state.lastError != null && typeof state.lastError !== 'string')
    throw new Error('备份清单不完整，请刷新后重试。')
  checkSettings(state.settings)
  const seen = new Set<string>()
  const entries = state.entries.map(item => {
    if (!reportFields(item, projectId) || seen.has(item.id) || typeof item.verification !== 'string' ||
        !Object.hasOwn(verification, item.verification) || item.manifestSha256 != null &&
          (typeof item.manifestSha256 !== 'string' || !digest.test(item.manifestSha256)))
      throw new Error('备份清单含重复、无效或不属于当前项目的记录，请刷新后重试。')
    seen.add(item.id)
    return item.manifestSha256 ? item : { ...item, verification: 'unchecked' as const }
  })
  return { ...state, entries }
}

function sameContent(expected: BackupReport, report: BackupReport) {
  return expected.id === report.id && expected.projectId === report.projectId &&
    expected.createdAt === report.createdAt && expected.schema === report.schema &&
    expected.files === report.files && expected.bytes === report.bytes &&
    (!expected.manifestSha256 || report.manifestSha256 === expected.manifestSha256)
}

export function currentBackup(entries: BackupEntry[], source: BackupReport) {
  const entry = entries.find(row => row.id === source.id)
  if (!entry || entry.verification !== 'verified' || !entry.manifestSha256 ||
      source.path !== entry.path || !sameContent(source, entry))
    throw new Error('所选备份已变化或校验未通过，请刷新清单并重新校验。')
  return entry
}

type Receipt =
  | { kind: 'backup' | 'import'; folder: string }
  | { kind: 'verify'; source: BackupEntry }
  | { kind: 'restore'; source: BackupEntry; folder: string }

export function checkReceipt(report: BackupReport, projectId: string, expected: Receipt) {
  const invalid = () => new Error('无法核对操作回执，请保留原项目、备份与所选目录，重新校验后再操作。')
  if (!reportFields(report, projectId) || typeof report.manifestSha256 !== 'string' || !digest.test(report.manifestSha256))
    throw invalid()
  if ('source' in expected && !sameContent(expected.source, report)) throw invalid()
  const path = pathKey(report.path)
  if (expected.kind === 'verify') {
    if (report.path !== expected.source.path) throw invalid()
  } else if (expected.kind === 'import') {
    if (path !== pathKey(expected.folder)) throw invalid()
  } else if (expected.kind === 'backup') {
    if (path !== pathKey(expected.folder) + '\\vss-backup-' + report.id) throw invalid()
  } else {
    const prefix = pathKey(expected.folder) + '\\vss-restore-'
    if (!path.startsWith(prefix) || !path.endsWith('\\project') || !validId(path.slice(prefix.length, -8)))
      throw invalid()
  }
  return report
}
