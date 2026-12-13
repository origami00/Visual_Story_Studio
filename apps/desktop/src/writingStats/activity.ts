import { measuredInvoke } from '../historyApi'

export interface ActivityQuery {
  projectId: string
  workId: string
  documentId: string
  expectedRevision: number
  sessionStartRevision: number | null
  dayStart: number
  dayEnd: number
}

// The trusted host verifies the receipt and operation chain and computes the
// non-whitespace sizes of the forward and inverse inserts. No manuscript text
// crosses this boundary. A replace child is also a chapter.save with batchId.
export interface VerifiedOperation {
  commandId: string
  commandType: string
  source: string
  batchId: string | null
  revision: number
  completedAt: number
  inserted: number
  removed: number
}

export interface ActivityReport {
  schema: number
  query: ActivityQuery
  dayComplete: boolean
  sessionComplete: boolean
  operations: VerifiedOperation[]
}

export type ActivityReader = (query: ActivityQuery) => Promise<ActivityReport>
export const readWritingActivity: ActivityReader =
  request => measuredInvoke('writing_activity', { request })

export interface Progress { inserted: number; removed: number; net: number; saves: number }
export interface Activity { day: Progress | null; session: Progress | null }

export function localDate(date = new Date()): string {
  return [String(date.getFullYear()).padStart(4,'0'), String(date.getMonth()+1).padStart(2,'0'),
    String(date.getDate()).padStart(2,'0')].join('-')
}

// Use consecutive calendar midnights, including 23- and 25-hour days.
export function localDay(day: string) {
  const [y,m,d] = day.split('-').map(Number)
  const start = new Date(y,m-1,d)
  if (!/^\d{4}-\d{2}-\d{2}$/.test(day) || day !== localDate(start)) throw new Error('日期无效。')
  return {dayStart:start.getTime(), dayEnd:new Date(y,m-1,d+1).getTime()}
}

function valid(ok: boolean) {
  if (!ok) throw new Error('写作记录与当前作品或版本不一致，请刷新后再核对。')
}

function add(to: Progress | null, op: VerifiedOperation) {
  if (!to) return
  to.inserted += op.inserted
  to.removed += op.removed
  valid(Number.isSafeInteger(to.inserted) && Number.isSafeInteger(to.removed))
  to.net = to.inserted - to.removed
  to.saves++
}

function identical(a: VerifiedOperation, b: VerifiedOperation) {
  return a.revision === b.revision && a.completedAt === b.completedAt && a.source === b.source &&
    a.commandType === b.commandType && a.batchId === b.batchId &&
    a.inserted === b.inserted && a.removed === b.removed
}

export function aggregate(q: ActivityQuery, report: ActivityReport): Activity {
  const r = report?.query
  const start = q.sessionStartRevision
  valid(report?.schema === 1 && !!r && Array.isArray(report.operations) &&
    r.projectId === q.projectId && r.workId === q.workId && r.documentId === q.documentId &&
    r.expectedRevision === q.expectedRevision && r.sessionStartRevision === start &&
    r.dayStart === q.dayStart && r.dayEnd === q.dayEnd && q.dayStart < q.dayEnd &&
    Number.isSafeInteger(q.expectedRevision) && q.expectedRevision > 0 &&
    (start === null || (Number.isSafeInteger(start) && start > 0 && start <= q.expectedRevision)))
  const empty = (): Progress => ({inserted:0, removed:0, net:0, saves:0})
  const day = report.dayComplete === true ? empty() : null
  const session = report.sessionComplete === true && start !== null ? empty() : null
  const commands = new Map<string, VerifiedOperation>()
  const revisions = new Set<number>()
  for (const op of report.operations) {
    valid(!!op && typeof op.commandId === 'string' && !!op.commandId &&
      typeof op.commandType === 'string' && !!op.commandType && typeof op.source === 'string' && !!op.source &&
      (op.batchId === null || (typeof op.batchId === 'string' && !!op.batchId)) &&
      Number.isSafeInteger(op.revision) && op.revision >= 2 && op.revision <= q.expectedRevision &&
      Number.isSafeInteger(op.completedAt) && op.completedAt >= 0 &&
      Number.isSafeInteger(op.inserted) && op.inserted >= 0 && Number.isSafeInteger(op.removed) && op.removed >= 0)
    const last = commands.get(op.commandId)
    if (last) {
      valid(identical(last,op))
      continue
    }
    commands.set(op.commandId,op)
    valid(!revisions.has(op.revision))
    revisions.add(op.revision)
    if (op.source !== 'user' || op.batchId !== null ||
        (op.commandType !== 'chapter.save' && op.commandType !== 'document.save')) continue
    if (op.completedAt >= q.dayStart && op.completedAt < q.dayEnd) add(day,op)
    if (start !== null && op.revision > start) add(session,op)
  }
  return {day,session}
}
