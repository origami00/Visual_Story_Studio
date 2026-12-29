import { describe, expect, it } from 'vitest'
import type { BackupEntry, BackupView } from './backupApi'
import { allBackups, checkDestination, checkedCatalog, checkReceipt, currentBackup, filterBackups,
  localTime, sizeLabel, validFolder } from './backupCatalog'

const uuid = (n: number) => '00000000-2222-4333-8444-' + String(n).padStart(12, '0')
const projectId = uuid(101)
const folder = 'E:\\样本'
const first: BackupEntry = {
  id: uuid(1), projectId, createdAt: 1700000000, path: folder + '\\vss-backup-' + uuid(1),
  files: 8, bytes: 2 ** 31, verification: 'verified', schema: 27, manifestSha256: 'a'.repeat(64),
}
const second = { ...first, id: uuid(2), bytes: 6000, schema: 4, path: 'E:\\不同目录\\同名', verification: 'failed' as const }
const third = { ...second, id: uuid(3), createdAt: first.createdAt + 1, path: 'F:\\其他\\同名' }
const state: BackupView = { entries: [third, second, first], settings: { enabled: false, intervalMinutes: 5, folder: null } }

describe('project backup catalog', () => {
  it('matches path, date and partial ID, combines filters, and leaves the source order intact', () => {
    const query = 'Ｅ:/不同目录  ' + localTime(second.createdAt).split(' ')[0] + ' 000002'
    const filters = { ...allBackups, query, status: 'failed' as const, schema: '4' }
    expect(filterBackups(state.entries, filters)).toEqual([second])
    expect(filterBackups(state.entries, { ...filters, status: 'unchecked' })).toEqual([])
    expect(filterBackups(state.entries, { ...filters, schema: '27' })).toEqual([])
    expect(filterBackups(state.entries, { ...allBackups, query: '同名' })).toEqual([third, second])
    expect(state.entries).toEqual([third, second, first])
  })

  it('orders ties by time then stable identity and formats large files', () => {
    for (const [order, ids] of [['newest', [3, 1, 2]], ['oldest', [1, 2, 3]], ['largest', [1, 3, 2]], ['smallest', [3, 2, 1]]] as const)
      expect(filterBackups(state.entries, { ...allBackups, order }).map(e => e.id)).toEqual(ids.map(uuid))
    expect(sizeLabel(2 ** 31)).toBe('2 GiB')
  })

  it('keeps older catalog records visible but requires a fresh verification to pin a manifest', () => {
    const old = { ...first, manifestSha256: undefined }
    const [row] = checkedCatalog({ ...state, entries: [old] }, projectId).entries
    expect(row.verification).toBe('unchecked')
    expect(() => currentBackup([row], first)).toThrow()
    expect(checkReceipt(first, projectId, { kind: 'verify', source: row })).toBe(first)
    expect(currentBackup([first], first)).toBe(first)
  })

  it('rejects malformed, duplicate or cross-project records and invalid settings', () => {
    for (const change of [{ id: 'bad' }, { projectId: uuid(80) }, { bytes: -1 }, { files: 2 }, { schema: 3 },
      { createdAt: 9e12 }, { path: '../other' }, { manifestSha256: 'short' }])
      expect(() => checkedCatalog({ ...state, entries: [{ ...first, ...change }] }, projectId)).toThrow()
    expect(() => checkedCatalog({ ...state, entries: [first, first] }, projectId)).toThrow()
    expect(() => checkedCatalog({ ...state, settings: { ...state.settings, enabled: true } }, projectId)).toThrow()
  })

  it('rejects paths within the project or any known backup, including extended paths and case changes', () => {
    const root = 'D:\\旧稿'
    for (const path of ['d:/旧稿', '\\\\?\\D:\\旧稿\\资料', second.path, third.path + '\\project', 'D:\\稿\\..\\旧稿'])
      expect(() => checkDestination(path, root, state.entries)).toThrow()
    expect(validFolder('D:\\')).toBe(true)
    expect(validFolder('\\\\?\\D:\\合成目录')).toBe(true)
    expect(() => checkDestination(root + '二', root, state.entries)).not.toThrow()
  })

  it('binds creation and import to the selected parent or exact source directory', () => {
    expect(checkReceipt(first, projectId, { kind: 'backup', folder })).toBe(first)
    expect(checkReceipt(first, projectId, { kind: 'import', folder: first.path })).toBe(first)
    expect(() => checkReceipt(first, projectId, { kind: 'import', folder })).toThrow()
    expect(() => checkReceipt({ ...first, id: uuid(4) }, projectId, { kind: 'backup', folder })).toThrow()
  })

  it('refuses replaced records, mismatched metadata and wrong restore locations', () => {
    const plan = { kind: 'restore' as const, source: first, folder: 'F:\\独立目录' }
    const path = plan.folder + '\\vss-restore-' + uuid(99) + '\\project'
    expect(checkReceipt({ ...first, path }, projectId, plan).path).toBe(path)
    for (const change of [{ id: uuid(30) }, { bytes: 12 }, { files: 6 }, { createdAt: 0 }, { schema: 28 },
      { manifestSha256: 'b'.repeat(64) }, { projectId: uuid(31) }]) {
      expect(() => checkReceipt({ ...first, ...change, path }, projectId, plan)).toThrow()
      expect(() => currentBackup([{ ...first, ...change }], first)).toThrow()
    }
    for (const other of [first.path, path + '\\data', path.replace('独立目录', '异地'), path.replace(uuid(99), '..')])
      expect(() => checkReceipt({ ...first, path: other }, projectId, plan)).toThrow()
    expect(() => currentBackup([{ ...first, verification: 'failed' }], first)).toThrow()
    expect(() => currentBackup([], first)).toThrow()
  })
})
