import { invoke } from '@tauri-apps/api/core'

export interface BackupReport {
  id: string
  projectId: string
  createdAt: number // Unix seconds in the backup index.
  schema: number
  files: number
  bytes: number
  path: string
  manifestSha256?: string // Absent on catalog records created before manifest pinning.
}

export interface BackupEntry extends BackupReport {
  verification: 'verified' | 'failed' | 'unchecked'
}
export interface BackupSettings {
  enabled: boolean
  intervalMinutes: number
  folder: string | null
}
export interface BackupFolder { token: string; path: string }
export type BackupView = { entries: BackupEntry[]; settings: BackupSettings; lastError?: string | null }
export type BackupPurpose = 'backup' | 'restore' | 'verify'

export const backupApi = {
  state: (projectId: string) =>
    invoke<BackupView>('backup_state', { projectId }),
  choose: (projectId: string, purpose: BackupPurpose) =>
    invoke<BackupFolder | null>('backup_choose', { projectId, purpose }),
  release: (token: string) => invoke<void>('backup_release', { token }),
  configure: (projectId: string, token: string | null, enabled: boolean, intervalMinutes: number) =>
    invoke<BackupSettings>('backup_configure', { projectId, token, enabled, intervalMinutes }),
  create: (projectId: string, token: string, jobId: string) =>
    invoke<BackupReport>('backup_create', { projectId, token, jobId }),
  verify: (projectId: string, backupId: string, jobId: string) =>
    invoke<BackupReport>('backup_verify', { projectId, backupId, jobId }),
  import: (projectId: string, token: string, jobId: string) =>
    invoke<BackupReport>('backup_import', { projectId, token, jobId }),
  restore: (projectId: string, backupId: string, token: string, jobId: string) =>
    invoke<BackupReport>('backup_restore', { projectId, backupId, token, jobId }),
  cancel: (jobId: string) => invoke<boolean>('backup_cancel', { jobId }),
}
