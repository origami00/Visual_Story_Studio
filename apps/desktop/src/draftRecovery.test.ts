import { expect, it, vi } from 'vitest'
import { affectedDrafts, draftDirectory, DraftRecovery } from './draftRecovery'
import type { DraftAction, RecoveryDraft } from './historyApi'
import type { Project, Work } from './native'

function setup() {
  function work(id: string, documentId: string, revision: number): Work {
    return {
      id, documentId, title: '旧渡口', revision, sectioned: true, updatedAt: 10,
      chapters: ['甲', '乙'].map((text, i) => ({
        id: documentId + i, text, title: '离船', archived: false, updatedAt: 10,
      })),
    }
  }
  const first = work('A', 'A1', 5)
  const second = work('B', 'B1', 7)
  const other = work('A', 'A2', 5)
  const works = [first, second, other]
  const drafts = [first, second, first, other].map((w, index): RecoveryDraft => ({
    id: 'draft-' + index, hash: String(index).repeat(64), documentId: w.documentId,
    chapterId: w.chapters[index === 2 ? 1 : 0].id, baseRevision: w.revision,
    text: '草稿 ' + index + '\r\n𠮷野来送信。', createdAt: 11, canRestore: true,
  }))
  const project: Project = { id: 'project', title: '合成', path: 'Synthetic', works, drafts }
  const rows = draftDirectory(project)!
  const selected = rows[2]
  const service = {
    export: vi.fn(async (_title: string, _text: string): Promise<string | null> => 'Synthetic/副本.txt'),
    resolve: vi.fn(async (_id: string, _draft: RecoveryDraft, _revision: number, _action: DraftAction, _key: string) =>
      next.works[0]),
    refresh: vi.fn(async (_id: string) => next),
  }
  const next = structuredClone(project)
  next.drafts = next.drafts!.filter(d => d.id !== selected.draft.id).reverse()
  const recovered = () => {
    next.works[0].revision++
    next.works[0].chapters[1].text = selected.draft.text
    next.drafts!.find(d => d.id === drafts[0].id)!.canRestore = false
  }
  return { resolver: new DraftRecovery(service), service, project, next, selected, rows, recovered, drafts }
}

it('distinguishes duplicate titles, sibling chapters and separate manuscripts of one work', () => {
  const {project, rows, selected} = setup()
  expect(new Set(rows.map(row => row.key)).size).toBe(4)
  expect(rows.map(row => row.chapterNumber)).toEqual([1, 1, 2, 1])
  expect(affectedDrafts(rows, selected)).toBe(1)
  project.works[0].chapters[0].archived = true
  expect(affectedDrafts(draftDirectory(project)!, selected)).toBe(0)
})

it('restores only the selection, preserving other slots in order using refreshed eligibility', async () => {
  const {resolver, service, project, selected, recovered, drafts} = setup()
  recovered()
  const result = await resolver.perform(project, selected.key, 'recover')
  expect(service.resolve).toHaveBeenCalledExactlyOnceWith(project.id, drafts[2], 5, 'recover', expect.any(String))
  expect(service.refresh).toHaveBeenCalledExactlyOnceWith(project.id)
  const rows = draftDirectory(result.project!)!
  expect(rows.map(row => [row.draft.id, row.work.revision, row.canRecover])).toEqual([
    ['draft-0', 6, false], ['draft-1', 7, true], ['draft-3', 5, true],
  ])
  await expect(resolver.perform(result.project!, rows[0].key, 'recover')).rejects.toThrow()
  expect(service.resolve).toHaveBeenCalledTimes(1)
  expect(project.works[0].chapters[1].text).toBe('乙')
})

it.each(['hash', 'slot', 'project', 'revision', 'chapter', 'archived', 'unlinked', 'duplicate', 'duplicate chapter',
  'duplicate slot', 'invalid peer digest'])(
  'rejects a confirmation after a change to %s', async field => {
    const {resolver, service, project, selected, drafts} = setup()
    if (field === 'hash') drafts[2].hash = 'a'.repeat(64)
    if (field === 'slot') drafts[2].id = 'replacement'
    if (field === 'project') project.id = 'elsewhere'
    if (field === 'revision') project.works[0].revision++
    if (field === 'chapter') drafts[2].chapterId = 'missing'
    if (field === 'archived') project.works[0].chapters[1].archived = true
    if (field === 'unlinked') drafts[2].canRestore = false
    if (field === 'duplicate') drafts[0].id = drafts[2].id
    if (field === 'duplicate slot') drafts[0].chapterId = drafts[2].chapterId
    if (field === 'duplicate chapter') project.works[0].chapters.push({...project.works[0].chapters[1]})
    if (field === 'invalid peer digest') drafts[0].hash = 'stale'
    await expect(resolver.perform(project, selected.key, 'recover')).rejects.toThrow()
    expect(service.resolve).not.toHaveBeenCalled()
    expect(service.refresh).not.toHaveBeenCalled()
  },
)

it('backs up the selected UTF-8 text without consuming any slot', async () => {
  const {resolver, service, project, selected} = setup()
  const result = await resolver.perform(project, selected.key, 'backup')
  expect(result.message).toContain('Synthetic/副本.txt')
  expect(result.project).toBeUndefined()
  expect(service.export).toHaveBeenCalledExactlyOnceWith(expect.stringContaining('第2章 离船'), selected.draft.text)
  expect(service.resolve).not.toHaveBeenCalled()
  expect(service.refresh).not.toHaveBeenCalled()
})

it.each([null, '', ' ', false, {}, 'MIGRATION_COMMIT_UNKNOWN', 'incomplete.partial'])('keeps the slot if TXT export returns %j', async path => {
  const {resolver, service, project, selected} = setup()
  service.export.mockResolvedValueOnce(path as string | null)
  await expect(resolver.perform(project, selected.key, 'copy')).rejects.toThrow()
  expect(service.resolve).not.toHaveBeenCalled()
  expect(resolver.unconfirmed).toBe(false)
})

it.each(['PROJECT_BUSY', 'MIGRATION_SQL_FAILED'])(
  'requires another TXT export after %s, preserving the draft when the picker is cancelled', async code => {
    const {resolver, service, project, selected} = setup()
    service.export.mockResolvedValueOnce('Synthetic/原位置.txt').mockResolvedValueOnce(null)
      .mockResolvedValueOnce('Synthetic/新位置.txt')
    service.resolve.mockRejectedValueOnce(code === 'PROJECT_BUSY' ? new Error(code) : code)
    const copy = () => resolver.perform(project, selected.key, 'copy')
    await expect(copy()).rejects.toThrow(/原位置\.txt.*草稿仍待处理.*重新选择/)
    expect(resolver.unconfirmed).toBe(false)
    await expect(copy()).rejects.toThrow('已取消另存')
    expect(service.resolve).toHaveBeenCalledTimes(1)
    expect(service.refresh).not.toHaveBeenCalled()
    const result = await copy()
    expect(result.message).toContain('Synthetic/新位置.txt')
    expect(result.message).not.toContain('原位置')
    expect(service.export).toHaveBeenCalledTimes(3)
    expect(service.resolve).toHaveBeenCalledTimes(2)
    expect(service.resolve.mock.calls[1]).toEqual(service.resolve.mock.calls[0])
    expect(service.refresh).toHaveBeenCalledTimes(1)
  },
)

it('replays only the same copy command after a lost reply, including across a busy retry', async () => {
  const {resolver, service, project, selected, rows} = setup()
  service.resolve.mockRejectedValueOnce('MIGRATION_COMMIT_UNKNOWN').mockRejectedValueOnce('PROJECT_BUSY')
  await expect(resolver.perform(project, selected.key, 'copy')).rejects.toBe('MIGRATION_COMMIT_UNKNOWN')
  await expect(resolver.perform(project, selected.key, 'copy')).rejects.toBe('PROJECT_BUSY')
  expect(resolver.unconfirmed).toBe(true)
  await expect(resolver.perform(project, rows[0].key, 'copy')).rejects.toThrow()
  await expect(resolver.perform(project, selected.key, 'disk')).rejects.toThrow()
  const result = await resolver.perform(project, selected.key, 'copy')
  expect(result.message).toContain('Synthetic/副本.txt')
  expect(service.export).toHaveBeenCalledTimes(1)
  expect(service.resolve.mock.calls).toEqual(Array(3).fill(service.resolve.mock.calls[0]))
  expect(resolver.unconfirmed).toBe(false)
})

it('retains the TXT path after a failed refresh and a refusal during replay', async () => {
  const {resolver, service, project, selected} = setup()
  const copy = () => resolver.perform(project, selected.key, 'copy')
  service.refresh.mockRejectedValueOnce('PROJECT_BUSY')
  await expect(copy()).rejects.toBe('PROJECT_BUSY')
  service.resolve.mockRejectedValueOnce('MIGRATION_SQL_FAILED')
  await expect(copy()).rejects.toBe('MIGRATION_SQL_FAILED')
  expect(resolver.unconfirmed).toBe(true)
  expect((await copy()).message).toContain('Synthetic/副本.txt')
  expect(service.export).toHaveBeenCalledTimes(1)
  expect(service.resolve.mock.calls).toEqual(Array(3).fill(service.resolve.mock.calls[0]))
  expect(resolver.unconfirmed).toBe(false)
})

it('lets an author choose another draft after a definitive refusal and never reuses a TXT proof by hash alone', async () => {
  const {resolver, service, project, rows, selected, drafts} = setup()
  service.resolve.mockRejectedValue('PROJECT_BUSY')
  await expect(resolver.perform(project, selected.key, 'copy')).rejects.toThrow('项目正被占用')
  expect(resolver.unconfirmed).toBe(false)
  drafts[0].hash = drafts[2].hash
  const updated = draftDirectory(project)!
  await expect(resolver.perform(project, updated[0].key, 'copy')).rejects.toThrow('项目正被占用')
  expect(service.export).toHaveBeenCalledTimes(2)
  expect(service.export.mock.calls[1][1]).toEqual(rows[0].draft.text)
  expect(service.resolve.mock.calls[0][4]).not.toEqual(service.resolve.mock.calls[1][4])
})

it.each(['missing receipt', 'wrong document', 'revision', 'selected body', 'other chapter', 'lost refresh',
  'wrong project', 'selected still pending', 'unselected missing', 'unselected changed', 'creative missing'])(
  'holds the gate on %s and verifies a replay using exactly the original command', async fault => {
    const {resolver, service, project, selected, next, recovered} = setup()
    recovered()
    const updated = structuredClone(next.works[0])
    const response = structuredClone(next)
    if (fault === 'missing receipt') service.resolve.mockResolvedValueOnce(null as unknown as Work)
    else {
      if (fault === 'wrong document') updated.documentId = 'other'
      if (fault === 'revision') updated.revision++
      if (fault === 'selected body') updated.chapters[1].text = 'wrong'
      if (fault === 'other chapter') updated.chapters[0].text = 'wrong'
      service.resolve.mockResolvedValueOnce(updated)
    }
    if (fault === 'lost refresh') service.refresh.mockRejectedValueOnce('PROJECT_BUSY')
    if (fault === 'wrong project') response.id = 'other'
    if (fault === 'selected still pending') response.drafts![0] = selected.draft
    if (fault === 'unselected missing') response.drafts!.pop()
    if (fault === 'unselected changed') response.drafts![0].hash = 'f'.repeat(64)
    if (fault === 'creative missing') {
      project.creativeDrafts = next.creativeDrafts = [{id: 'creative', hash: 'h'} as NonNullable<Project['creativeDrafts']>[number]]
    }
    if (fault !== 'lost refresh') service.refresh.mockResolvedValueOnce(response)
    await expect(resolver.perform(project, selected.key, 'recover')).rejects.toBeDefined()
    expect(resolver.unconfirmed).toBe(true)
    await expect(resolver.perform(project, selected.key, 'disk')).rejects.toThrow()
    await resolver.perform(project, selected.key, 'recover')
    expect(service.resolve.mock.calls[1]).toEqual(service.resolve.mock.calls[0])
    expect(resolver.unconfirmed).toBe(false)
  },
)
