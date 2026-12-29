import { expect, it, vi } from 'vitest'
import { cleanExportSource, navigateExport, type ExportSource } from './exportNavigation'
import type { Project, Work } from './native'
import type { ReaderLocation } from './readerEdit'

const work: Work = {
  id: 'work', title: '远山', documentId: 'doc', revision: 4, sectioned: true, updatedAt: 1,
  chapters: ['当前\r\n章节', '前缀\r', '𠮷\r\n云e\u0301', ''].map((text, i) =>
    ({ id: 'c' + i, title: '同名章', text, archived: false, updatedAt: 1 })),
}
const sibling = { ...work, documentId: 'other', chapters: [{ ...work.chapters[2], id: 'sibling' }] }
const project: Project = {
  id: 'p', title: '合成项目', path: '/synthetic', works: [work, sibling], drafts: [], creativeDrafts: [],
  scripts: [], manuscriptDocuments: [work, sibling].map(w =>
    ({ documentId: w.documentId, workId: w.id, title: '正文', kind: 'novel' })),
}
const source: ExportSource = { project, work, chapterId: 'c0', view: 2 }
const target: ReaderLocation = { chapter: work.chapters[2], start: 3, end: 4 }

it('requires the exact saved revision, current editor and no pending recovery or exit decision', () => {
  const saver = { state: { status: 'clean' as const, revision: 4 }, awaitingExitDecision: false }
  const area = { dataset: { document: 'c0', view: '2' }, value: '当前\n章节' }
  expect(cleanExportSource(source, saver, area)).toBe(true)
  expect(cleanExportSource(source, saver, null)).toBe(true) // overview
  expect(cleanExportSource(source, null, area)).toBe(false)
  for (const status of ['dirty', 'saving', 'error'] as const)
    expect(cleanExportSource(source, { ...saver, state: { status, revision: 4 } }, area)).toBe(false)
  expect(cleanExportSource(source, { ...saver, state: { status: 'clean', revision: 5 } }, area)).toBe(false)
  expect(cleanExportSource(source, { ...saver, awaitingExitDecision: true }, area)).toBe(false)
  for (const changed of [{ ...area, value: '尚未同步' }, { ...area, dataset: { document: 'c1', view: '2' } },
    { ...area, dataset: { document: 'c0', view: '3' } }])
    expect(cleanExportSource(source, saver, changed)).toBe(false)
  for (const key of ['drafts', 'creativeDrafts'])
    expect(cleanExportSource({ ...source, project: { ...project, [key]: [{}] } }, saver, area)).toBe(false)
})

it('reads the project once per navigation and opens the exact chapter, including LF ranges and empty EOF', async () => {
  const fresh = structuredClone(project)
  fresh.works[0].updatedAt++ // the saver uses a local clock
  fresh.works[0].chapters[0].updatedAt++
  fresh.works.reverse()
  for (const location of [target, { chapter: work.chapters[0], start: 2, end: 3 },
    { chapter: work.chapters[3], start: 0, end: 0 }]) {
    const read = vi.fn(async () => fresh), activate = vi.fn()
    expect(await navigateExport(source, location, () => true, read, activate)).toBe(true)
    expect(read).toHaveBeenCalledExactlyOnceWith(project.id)
    expect(activate).toHaveBeenCalledExactlyOnceWith(location.chapter.id)
  }
})

it('does not install changed, ambiguous or incomplete native projects even with a matching target', async () => {
  const changes: ((p: Project) => unknown)[] = [
    p => p.id = 'different', p => p.path += '/other', p => p.title += '（副本）',
    p => delete p.drafts, p => delete p.creativeDrafts, p => Object.assign(p, { drafts: {} }),
    p => Object.assign(p, { drafts: [{}] }), p => Object.assign(p, { creativeDrafts: [{}] }),
    p => delete p.manuscriptDocuments, p => delete p.scripts, p => p.manuscriptDocuments!.shift(),
    p => p.manuscriptDocuments!.push(p.manuscriptDocuments![0]), p => p.manuscriptDocuments![0].workId = 'other',
    p => p.scripts!.push({ ...p.manuscriptDocuments![0], kind: 'screenplay' }),
    p => p.works.push(p.works[0]), p => p.works[0].id = 'other', p => p.works[0].revision++,
    p => p.works[0].title += '（副本）', p => p.works[0].sectioned = false,
    p => p.works[0].chapters[0].text = '当前\n章节', p => p.works[0].chapters[1].text = '新前缀\r',
    p => p.works[0].chapters[2].text = '𠮷\n云e\u0301', p => p.works[0].chapters[2].archived = true,
    p => p.works[0].chapters[0].archived = true, p => p.works[0].chapters[2].title += '二',
    p => p.works[0].chapters.reverse(), p => p.works[0].chapters.pop(),
    p => p.works[0].chapters[1].id = 'c2',
  ]
  const activate = vi.fn()
  for (const change of changes) {
    const fresh = structuredClone(project)
    change(fresh)
    expect(await navigateExport(source, target, () => true, async () => fresh, activate), String(change)).toBe(false)
  }
  expect(activate).not.toHaveBeenCalled()
})

it('refuses another manuscript, stale chapter, split graphemes and invalid LF offsets', async () => {
  const activate = vi.fn()
  const invalid = [{ ...target, chapter: sibling.chapters[0] }, { ...target, chapter: { ...target.chapter, text: '旧稿' } },
    ...[[0, 1], [1, 2], [4, 5], [6, 7], [4, 3], [0.5, 1]].map(([start, end]) => ({ ...target, start, end }))]
  for (const location of invalid)
    expect(await navigateExport(source, location, () => true, async () => project, activate)).toBe(false)
  expect(activate).not.toHaveBeenCalled()
})

it('abandons cancelled, failed and late reads without activating the editor or redirecting a mutable range', async () => {
  const activate = vi.fn(), read = vi.fn(async () => project)
  expect(await navigateExport(source, target, () => false, read, activate)).toBe(false)
  expect(read).not.toHaveBeenCalled()
  expect(await navigateExport(source, target, () => true, async () => { throw Error('busy') }, activate)).toBe(false)
  let valid = true
  const pending = navigateExport(source, target, () => valid, read, activate)
  valid = false
  expect(await pending).toBe(false)
  const other = { ...target }
  const stale = navigateExport(source, other, () => true, read, activate)
  other.end = 6
  expect(await stale).toBe(false)
  expect(activate).not.toHaveBeenCalled()
})
