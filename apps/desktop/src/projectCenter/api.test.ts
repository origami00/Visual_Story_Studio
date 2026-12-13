import { expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { diagnoseProject, listRegisteredProjects } from './api'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const ipc = vi.mocked(invoke)
const id = '12345678-1234-4abc-a000-0123456789ab'
const row = { id, title: '渡口', path: 'D:/Synthetic/渡口' }
const report = { projectId: id, status: 'ok', message: '检查通过', schemaVersion: 6,
  totalBytes: 1000, databaseBytes: 700, fileCount: 3, skippedCount: 0, truncated: false }

it('lists only registered metadata and only asks for diagnostics by ID on demand', async () => {
  ipc.mockResolvedValueOnce({ projects: [row], invalidCount: 2 })
  expect(await listRegisteredProjects()).toEqual({ projects: [row], invalidCount: 2 })
  expect(ipc.mock.calls).toEqual([['list_registered_projects']])
  ipc.mockResolvedValueOnce(report)
  expect(await diagnoseProject(id)).toEqual(report)
  expect(ipc.mock.calls[1]).toEqual(['diagnose_project', { projectId: id }])
})

it('rejects a stale or contradictory report instead of showing a false all-clear', async () => {
  for (const patch of [
    { projectId: 'other' }, { status: 'other' }, { totalBytes: 100 }, { fileCount: -1 },
    { schemaVersion: null }, { truncated: true }, { skippedCount: 1 }, { status: 'identityMismatch' },
  ]) {
    ipc.mockResolvedValueOnce({ ...report, ...patch })
    await expect(diagnoseProject(id)).rejects.toThrow(/诊断/)
  }
})

it('keeps missing projects and partial scans distinct from a zero-byte project', async () => {
  const missing = { ...report, status: 'missing', totalBytes: null, databaseBytes: null,
    fileCount: null, skippedCount: null, schemaVersion: null, message: '目录不存在' }
  ipc.mockResolvedValueOnce(missing)
  expect(await diagnoseProject(id)).toEqual(missing)
  const incomplete = { ...report, status: 'partial', skippedCount: 2, message: '跳过链接' }
  ipc.mockResolvedValueOnce(incomplete)
  expect(await diagnoseProject(id)).toEqual(incomplete)
})

it('does not let invalid or duplicated identities into the registry', async () => {
  for (const projects of [[row, row], [{ ...row, id: 'id' }], [{ ...row, path: null }]]) {
    ipc.mockResolvedValueOnce({ projects, invalidCount: 0 })
    await expect(listRegisteredProjects()).rejects.toThrow(/登记/)
  }
})
