import type { DraftAction, RecoveryDraft } from './historyApi'
import { explain, type Chapter, type Project, type Work } from './native'

export type RecoveryAction = DraftAction | 'backup'
export interface DraftEntry {
  key: string
  draft: RecoveryDraft
  work: Work
  chapter: Chapter
  document: string
  chapterNumber: number
  canRecover: boolean
}

// A chapter slot can keep its ID when the text changes. Bind the comparison
// and its confirmation to the exact slot contents and displayed disk version.
export function draftDirectory(project: Project): DraftEntry[] | undefined {
  if (!Array.isArray(project.drafts)) return
  const entries: DraftEntry[] = []
  const ids = new Set<string>()
  const slots = new Set<Chapter>()
  const chapters = new Map<Work, Map<string, { chapter: Chapter; chapterNumber: number }>>()
  const documents = new Map(project.works.map(work => [work.documentId, work]))
  if (documents.size !== project.works.length) return
  const titles = new Map(project.manuscriptDocuments?.map(doc => [doc.documentId, doc.title]))
  for (const draft of project.drafts) {
    const work = documents.get(draft?.documentId)
    if (!work || !Number.isSafeInteger(work.revision) || work.revision < 1 ||
        typeof draft.id !== 'string' || !draft.id || ids.has(draft.id) ||
        typeof draft.hash !== 'string' || !/^[a-f0-9]{64}$/.test(draft.hash) ||
        typeof draft.text !== 'string' || !Number.isSafeInteger(draft.baseRevision) || draft.baseRevision < 1) return
    if (!chapters.has(work)) {
      let ordinal = 0
      const index = new Map(work.chapters.map(chapter =>
        [chapter.id, {chapter, chapterNumber: chapter.archived ? 0 : ++ordinal}]))
      if (index.size !== work.chapters.length) return
      chapters.set(work, index)
    }
    const item = chapters.get(work)?.get(draft.chapterId)
    if (!item || slots.has(item.chapter)) return
    const {chapter, chapterNumber} = item
    ids.add(draft.id)
    slots.add(chapter)
    entries.push({
      key: JSON.stringify([project.id, work.id, work.documentId, chapter.id, draft.id,
        draft.hash, draft.baseRevision, work.revision]),
      draft, work, chapter,
      document: titles.get(work.documentId) ?? '正文',
      chapterNumber,
      canRecover: draft.canRestore === true && !chapter.archived && draft.baseRevision === work.revision &&
        work.revision < Number.MAX_SAFE_INTEGER,
    })
  }
  return entries
}

export function affectedDrafts(entries: DraftEntry[], selected: DraftEntry) {
  return entries.filter(entry => entry.key !== selected.key && entry.canRecover &&
    entry.work.documentId === selected.work.documentId).length
}

interface DraftService {
  export: (title: string, text: string) => Promise<string | null>
  resolve: (projectId: string, draft: RecoveryDraft, expectedRevision: number,
    action: DraftAction, commandId: string) => Promise<Work>
  refresh: (projectId: string) => Promise<Project>
}
interface Attempt {
  key: string
  action: DraftAction
  commandId: string
  path?: string
  uncertain: boolean
}
export class UnconfirmedDraft extends Error {}

const mismatch = '草稿、章节或磁盘版本发生变化。请保留项目目录，重新打开项目核对。'

function confirmWork(updated: Work, entry: DraftEntry, recover: boolean) {
  const {work, chapter, draft} = entry
  if (updated?.id !== work.id || updated.documentId !== work.documentId ||
      updated.revision !== work.revision + (recover ? 1 : 0) ||
      !Array.isArray(updated.chapters) || updated.chapters.length !== work.chapters.length ||
      !work.chapters.every((before, index) => {
        const after = updated.chapters[index]
        return after?.id === before.id && after.archived === before.archived && after.title === before.title &&
          after.text === (recover && before.id === chapter.id ? draft.text : before.text)
      })) throw new Error(mismatch)
}

// resolve_draft returns only a Work. In particular, disk and copy leave its
// contents unchanged. Require a fresh native view of the actual pending slots
// before advancing the queue or unlocking the editor.
function confirmQueue(before: Project, fresh: Project, entry: DraftEntry, recover: boolean) {
  if (fresh?.id !== before.id || fresh.path !== before.path || !Array.isArray(fresh.works)) throw new Error(mismatch)
  const work = fresh.works.find(w => w.documentId === entry.work.documentId)
  if (!work) throw new Error(mismatch)
  confirmWork(work, entry, recover)
  const entries = draftDirectory(fresh)
  const remaining = before.drafts!.filter(d => d.id !== entry.draft.id)
  if (!entries || entries.length !== remaining.length) throw new Error(mismatch)
  const available = new Map(entries.map(row => [row.draft.id, row.draft]))
  // Preserve the author's directory order even if the write reordered works.
  const drafts = remaining.map(old => {
    const current = available.get(old.id)
    if (!current || current.hash !== old.hash || current.text !== old.text ||
        current.documentId !== old.documentId || current.chapterId !== old.chapterId ||
        current.baseRevision !== old.baseRevision) throw new Error(mismatch)
    return current
  })
  if (before.creativeDrafts?.some(d => !fresh.creativeDrafts?.some(other =>
    d.id === other.id && d.hash === other.hash))) throw new Error(mismatch)
  return { ...fresh, drafts }
}

// Owned by just one writer session. Neither a native retry key nor a completed
// TXT export may be reused for another selection, action or project opening.
export class DraftRecovery {
  private attempt?: Attempt
  constructor(private readonly service: DraftService) {}

  get unconfirmed() { return !!this.attempt?.uncertain }

  async perform(project: Project, key: string, action: RecoveryAction) {
    const entry = draftDirectory(project)?.find(row => row.key === key)
    if (!entry || (action === 'recover' && !entry.canRecover)) throw new Error(mismatch)
    const { work, chapter, draft } = entry
    if (this.unconfirmed && (this.attempt?.key !== key || this.attempt.action !== action)) {
      throw new Error('上一次操作的结果尚未确认，请先重试原操作。')
    }
    const copy = async () => {
      const position = chapter.archived ? '已归档' : '第' + entry.chapterNumber + '章'
      const path = await this.service.export(
        [work.title, entry.document, position + ' ' + chapter.title, '恢复草稿'].join(' - '), draft.text)
      if (path === null) throw new Error('已取消另存。草稿仍在，请重新选择。')
      if (typeof path !== 'string' || !/\.txt$/i.test(path)) throw new Error('无法核对 TXT 副本。草稿仍在，请检查另存位置。')
      return path
    }
    if (action === 'backup') return { message: '已备份，草稿仍待处理。副本位于 ' + await copy() }
    if (this.attempt?.key !== key || this.attempt.action !== action) {
      this.attempt = { key, action, commandId: crypto.randomUUID(), uncertain: false }
    }
    const attempt = this.attempt
    if (action === 'copy') attempt.path ??= await copy()
    const recover = action === 'recover'
    let updated: Work
    try {
      updated = await this.service.resolve(project.id, draft, work.revision, action, attempt.commandId)
    } catch (error) {
      // A refusal on replay cannot establish the outcome of the original call.
      const code = error instanceof Error ? error.message : error
      if (code !== 'PROJECT_BUSY' && code !== 'MIGRATION_SQL_FAILED') attempt.uncertain = true
      // After a definite refusal the author can move or remove the earlier
      // copy. A new choice to retire the draft must first write a fresh TXT.
      if (!attempt.uncertain && attempt.path) {
        const path = attempt.path
        attempt.path = undefined
        throw new Error(explain(error) + ' 上次已另存到 ' + path + '。草稿仍待处理，下次另存时会重新选择目录。')
      }
      throw error
    }
    attempt.uncertain = true
    confirmWork(updated, entry, recover)
    const next = confirmQueue(project, await this.service.refresh(project.id), entry, recover)
    this.attempt = undefined
    const message = recover ? '已找回草稿。原稿可从版本历史中恢复。' :
      action === 'copy' ? '草稿副本已保存到 ' + attempt.path : '已保留磁盘正文。'
    return { project: next, message, documentId: work.documentId, chapterId: chapter.id }
  }
}
