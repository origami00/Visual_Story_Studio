import { afterEach, expect, it, vi } from 'vitest'
import type { ProjectSummary } from '../native'
import { filterProjects, ProjectPreferences, recordProjectOpened, type Preferences } from './catalog'

const a = 'aaaaaaaa-0000-4000-8000-000000000001'
const b = 'bbbbbbbb-0000-4000-9000-000000000002'
const c = 'cccccccc-0000-4000-a000-000000000003'
const absent = 'dddddddd-0000-4000-b000-000000000004'
const projects: ProjectSummary[] = [
  { id: a, title: '潮声 Ａ１', path: 'F:\\小说\\Draft 甲' },
  { id: b, title: '潮声 Ａ１', path: 'E:\\存档\\乙' },
  { id: c, title: '夜渡', path: 'F:\\小说\\Draft 丙' },
]
const empty = { pinned: [], hidden: [], recent: [] }
const key = 'vss.writer.project-center.v1'

function storage() {
  const data = new Map<string, string>()
  vi.stubGlobal('localStorage', {
    getItem: (name: string) => data.get(name) ?? null,
    setItem: (name: string, value: string) => { data.set(name, value) },
  })
  return data
}
afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

it('matches all words across title, Windows path and ID without conflating identical titles', () => {
  expect(filterProjects(projects, empty, 'all', '  ａ1　Ｆ：／小说  drAFT\tＡＡＡＡＡＡＡＡ ')).toEqual([projects[0]])
  expect(filterProjects(projects, empty, 'all', '潮声 存档')).toEqual([projects[1]])
  expect(filterProjects(projects, empty, 'all', 'F:\\小说 乙')).toEqual([])
  expect(filterProjects(projects, empty, 'all', '　')).toEqual(projects)
  expect(filterProjects(projects, empty, 'recent', '')).toEqual([])
})

it('keeps native order as a fallback, ranks pins before recent and hides everywhere but hidden', () => {
  const prefs = { pinned: [absent, b, c], hidden: [b], recent: [a, c, b] }
  expect(filterProjects(projects, prefs, 'all', '')).toEqual([projects[2], projects[0]])
  expect(filterProjects(projects, prefs, 'pinned', '')).toEqual([projects[2]])
  expect(filterProjects(projects, prefs, 'recent', '')).toEqual([projects[0], projects[2]])
  expect(filterProjects(projects, prefs, 'hidden', '潮声')).toEqual([projects[1]])
  expect(filterProjects(projects, prefs, 'hidden', '夜渡')).toEqual([])
  expect(prefs.pinned).toEqual([absent, b, c])
  expect(projects.map(p => p.id)).toEqual([a, b, c])
})

it('persists only confirmed opens and IDs, restoring hidden projects without losing their pins', async () => {
  const data = storage()
  const store = new ProjectPreferences()
  expect(store.initial).toEqual(empty)
  expect(data.size).toBe(0)
  await store.update({ type: 'pin', id: b })
  await store.update({ type: 'pin', id: a })
  await recordProjectOpened(a)
  await recordProjectOpened(b)
  await store.update({ type: 'hide', id: a })
  expect(new ProjectPreferences().initial).toEqual({ pinned: [a, b], hidden: [a], recent: [b, a] })
  await recordProjectOpened(a)
  await recordProjectOpened(a)
  expect(new ProjectPreferences().initial).toEqual({ pinned: [a, b], hidden: [], recent: [a, b] })
  expect([...data.keys()]).toEqual([key])
  expect(JSON.parse(data.get(key)!)).toEqual({ version: 1, pinned: [a, b], hidden: [], recent: [a, b] })
})

it('restores in place, forgets a single visit or clears all visits, and keeps missing registrations', async () => {
  storage()
  const store = new ProjectPreferences()
  await store.update({ type: 'pin', id: absent })
  await store.update({ type: 'pin', id: a })
  await recordProjectOpened(a)
  await recordProjectOpened(b)
  await store.update({ type: 'hide', id: a })
  expect(await store.update({ type: 'restore', id: a })).toEqual({
    pinned: [a, absent], hidden: [], recent: [b, a],
  })
  expect((await store.update({ type: 'forget', id: b })).recent).toEqual([a])
  await store.update({ type: 'hide', id: a })
  await store.update({ type: 'unpin', id: a })
  expect(await store.update({ type: 'clearRecent' })).toEqual({ pinned: [absent], hidden: [a], recent: [] })
  expect(new ProjectPreferences().initial).toEqual({ pinned: [absent], hidden: [a], recent: [] })
})

it('applies each action to current storage under the same lock, even from two older snapshots', async () => {
  storage()
  const request = vi.fn(async (_key: string, run: () => Preferences) => {
    await Promise.resolve()
    return run()
  })
  vi.stubGlobal('navigator', { locks: { request } })
  const first = new ProjectPreferences()
  const second = new ProjectPreferences()
  const action = { type: 'pin' as const, id: a }
  const pending = first.update(action)
  action.id = c
  await Promise.all([pending, second.update({ type: 'hide', id: b })])
  expect(new ProjectPreferences().initial).toEqual({ pinned: [a], hidden: [b], recent: [] })
  expect(request.mock.calls.map(([name]) => name)).toEqual([key, key])
})

it('refuses a conflicting write during a synchronous fallback without Web Locks', async () => {
  const data = storage()
  vi.stubGlobal('navigator', {})
  const store = new ProjectPreferences()
  const other = JSON.stringify({ version: 1, ...empty, pinned: [c] })
  vi.spyOn(localStorage, 'getItem').mockImplementationOnce(() => {
    data.set(key, other)
    return null
  })
  await expect(store.update({ type: 'hide', id: a })).rejects.toThrow(/其他窗口/)
  expect(data.get(key)).toBe(other)
})

it('refuses noncanonical IDs, malformed or newer records and never rewrites them during open', async () => {
  const data = storage()
  const store = new ProjectPreferences()
  for (const id of [a.toUpperCase(), a.replace('-4', '-7'), a.replace('-8', '-c'), projects[0].path, a + '\n']) {
    await expect(store.update({ type: 'pin', id })).rejects.toThrow()
  }
  expect(data.size).toBe(0)
  for (const raw of ['{', 'null', 'x'.repeat(300000), '{"version":1,"recent":[]}',
    JSON.stringify({ ...empty, version: 2 }), JSON.stringify({ ...empty, version: 1, title: '新字段' }),
    JSON.stringify({ ...empty, version: 1, hidden: [a, a] }),
    JSON.stringify({ ...empty, version: 1, recent: [projects[0].path] })]) {
    data.set(key, raw)
    expect(new ProjectPreferences().warning).toBeTruthy()
    await expect(store.update({ type: 'clearRecent' })).rejects.toThrow()
    await expect(recordProjectOpened(c)).rejects.toThrow()
    expect(data.get(key)).toBe(raw)
  }
})

it('reports unavailable storage or exhausted quota without pretending the change was saved', async () => {
  const data = storage()
  await recordProjectOpened(a)
  const saved = data.get(key)
  const store = new ProjectPreferences()
  vi.spyOn(localStorage, 'setItem').mockImplementation(() => { throw new DOMException('quota', 'QuotaExceededError') })
  await expect(store.update({ type: 'hide', id: a })).rejects.toThrow(/保存/)
  expect(store.initial.hidden).toEqual([])
  expect(data.get(key)).toBe(saved)
  vi.spyOn(localStorage, 'getItem').mockImplementation(() => { throw new Error('denied') })
  const inaccessible = new ProjectPreferences()
  expect(inaccessible.warning).toBeTruthy()
  expect(inaccessible.initial).toEqual(empty)
  await expect(inaccessible.update({ type: 'clearRecent' })).rejects.toThrow()
  expect(data.get(key)).toBe(saved)
})
