import type { Source, Target } from './api'

export interface ComparePair {
  target: Target
  unitId: string
  leftHistoryId: string
  rightHistoryId: string | null
}

export interface CheckpointNumbers {
  left: number
  right: number | null
}

export interface CompareSide {
  historyId: string | null
  number: number
  text: string
  sha256: string
  bytes: number
}

export interface PreservedComparison {
  target: Target
  unitId: string
  left: CompareSide
  right: CompareSide
}

export interface CompareReply {
  contextHash: string
  comparison: PreservedComparison
}

const maxPairBytes = 4 * 1024 * 1024
const digest = /^[a-f0-9]{64}$/u

function sameTarget(received: Target, expected: Target) {
  if (!received || received.kind !== expected.kind || received.workId !== expected.workId) return false
  if (expected.kind === 'variant') {
    return received.kind === 'variant' && received.nodeId === expected.nodeId && received.variantId === expected.variantId
  }
  return received.kind !== 'variant' && received.documentId === expected.documentId
}

function validSize(side: CompareSide) {
  return side && typeof side.text === 'string' && Number.isSafeInteger(side.bytes) &&
    side.bytes >= side.text.length && side.bytes <= maxPairBytes
}

async function verifyText(side: CompareSide) {
  if (!Number.isSafeInteger(side.number) || side.number < 1 || typeof side.sha256 !== 'string' ||
    !digest.test(side.sha256) || /[\ud800-\udfff]/u.test(side.text)) throw Error('RECOVERY_COPY_INVALID')
  const bytes = new TextEncoder().encode(side.text)
  if (bytes.length !== side.bytes) throw Error('RECOVERY_COPY_INVALID')
  const hash = Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes)),
    byte => byte.toString(16).padStart(2, '0')).join('')
  if (hash !== side.sha256) throw Error('RECOVERY_COPY_INVALID')
}

export async function validComparison(reply: CompareReply, source: Source, pair: ComparePair, numbers: CheckpointNumbers) {
  if (!reply?.comparison) throw Error('RECOVERY_COPY_INVALID')
  if (reply.contextHash !== source.contextHash) throw Error('RECOVERY_COPY_STALE')
  const { comparison } = reply
  if (!validSize(comparison.left) || !validSize(comparison.right) ||
    comparison.left.bytes + comparison.right.bytes > maxPairBytes) throw Error('RECOVERY_COPY_INVALID')
  if (!sameTarget(comparison.target, pair.target) ||
    comparison.unitId !== pair.unitId || comparison.left.historyId !== pair.leftHistoryId ||
    comparison.right.historyId !== pair.rightHistoryId || comparison.left.number !== numbers.left ||
    (numbers.right !== null && comparison.right.number !== numbers.right)) throw Error('RECOVERY_COPY_STALE')
  await Promise.all([verifyText(comparison.left), verifyText(comparison.right)])
  return comparison
}

export const compareErrors: Record<string, string> = {
  RECOVERY_COMPARE_BUDGET: '两份完整正文合计超过 4 MiB，无法生成对照。可返回单份核验，完整正文保留在副本中。',
  RECOVERY_COMPARE_CHECKPOINT_UNAVAILABLE: '无法核对选中的历史检查点是否包含这段正文。请选择同一段正文的其他检查点。',
}
