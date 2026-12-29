import type { ProjectSummary, UpgradeInfo, UpgradeResult } from './native'

const idPattern = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u

export function isUpgradeId(value: unknown): value is string {
  return typeof value === 'string' && value.length === 36 && idPattern.test(value)
}

export function parseUpgradeRequirement(error: unknown) {
  const message = error instanceof Error ? error.message : error
  if (typeof message !== 'string') return undefined
  const parts = message.split(':')
  const [code, projectId, version] = parts
  if (parts.length !== 3 || code !== 'VSS_UPGRADE_REQUIRED' || !isUpgradeId(projectId)) return undefined
  const from = Number(version)
  if (!Number.isSafeInteger(from) || from < 4 || String(from) !== version) return undefined
  return { projectId, from }
}

export function matchesUpgradePlan(
  required: { projectId: string; from: number },
  info: UpgradeInfo | null | undefined,
  selected?: ProjectSummary,
): info is UpgradeInfo {
  // The installed native service supplies its own schema ceiling.
  return !!info && info.projectId === required.projectId && info.from === required.from &&
    (!selected || (selected.id === info.projectId && selected.title === info.title && selected.path === info.path)) &&
    Number.isSafeInteger(info.to) && info.to > info.from && isUpgradeId(info.token) &&
    typeof info.title === 'string' && !!info.title.trim() &&
    typeof info.path === 'string' && !!info.path.trim() &&
    Number.isSafeInteger(info.bytes) && info.bytes > 0
}

export function matchesUpgradeReceipt(info: UpgradeInfo, result: UpgradeResult | null | undefined) {
  return !!result && result.from === info.from && result.to === info.to &&
    result.project?.id === info.projectId && result.project.path === info.path && result.project.title === info.title &&
    Array.isArray(result.project.works) && typeof result.backupPath === 'string' && !!result.backupPath.trim()
}
