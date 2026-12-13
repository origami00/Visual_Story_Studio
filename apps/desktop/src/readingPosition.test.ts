import { afterEach, expect, it, vi } from 'vitest'
import type { Chapter, Project, Work } from './native'
import { lastChapter, lastWork, rememberChapter } from './readingPosition'

function work(id: string): Work {
  const chapter = (id: string, updatedAt: number, archived = false): Chapter =>
    ({ id, title: '同名章', text: '试写正文', updatedAt, archived })
  return {
    id, documentId: 'doc-' + id, title: '试写作品', revision: 1, updatedAt: 10, sectioned: true,
    chapters: [chapter('archived', 30, true), chapter('old', 1), chapter('new', 10), chapter('tie', 10)],
  }
}
const first = work('first')
const second = work('second')
const project: Project = { id: 'p', title: '试写项目', path: '试写路径', works: [first, second] }

function storage() {
  const data = new Map<string, string>()
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => data.set(key, value),
  })
  return data
}
afterEach(() => { vi.unstubAllGlobals() })

it('uses the supplied work order and the first most recently updated active chapter by default', () => {
  const data = storage()
  expect(lastWork({ ...project, works: [] })).toBeNull()
  expect(lastWork(project)).toBe(first)
  expect(lastChapter(project.id, first)).toBe(first.chapters[2])
  expect(data.size).toBe(0)
})

it('remembers each work independently within each project, even after reordering', () => {
  storage()
  rememberChapter('p', first.id, 'old')
  rememberChapter('p', second.id, 'tie')
  rememberChapter('other', first.id, 'tie')
  expect(lastWork(project)).toBe(second)
  expect(lastWork({ ...project, id: 'other' })).toBe(first)
  expect(lastChapter('p', first)).toBe(first.chapters[1])
  const reordered = { ...second, chapters: [...second.chapters.slice(2), ...second.chapters.slice(0, 2)] }
  expect(lastChapter('p', reordered)).toBe(second.chapters[3])
  expect(lastChapter('other', first)).toBe(first.chapters[3])
  expect(lastChapter('other', second)).toBe(second.chapters[2])
  rememberChapter('p', second.id, 'old')
  expect(lastChapter('p', reordered)).toBe(second.chapters[1])
})

it('ignores stale, archived and corrupt IDs without changing the project', () => {
  const data = storage()
  rememberChapter('p', 'removed', 'old')
  expect(lastWork(project)).toBe(first)
  for (const id of ['removed', 'archived']) {
    rememberChapter('p', second.id, id)
    expect(lastChapter('p', second)).toBe(second.chapters[2])
  }
  for (const key of data.keys()) data.set(key, '{"id":"old"}')
  expect(lastWork(project)).toBe(first)
  expect(lastChapter('p', second)).toBe(second.chapters[2])
  expect(() => lastChapter('p', { ...first, chapters: [first.chapters[0]] })).toThrow('没有可用的章节')
})

it('stores only IDs and leaves other preferences untouched', () => {
  const data = storage()
  data.set('vss.writer.preferences.v1', 'unchanged')
  rememberChapter('p', second.id, 'old')
  expect(data.get('vss.writer.preferences.v1')).toBe('unchanged')
  expect([...data.values()].sort()).toEqual(['old', 'second', 'unchanged'])
  expect(JSON.stringify([...data])).not.toMatch(/试写|同名章|doc-/)
})

it('keeps navigation available when storage reads and writes fail', () => {
  const denied = () => { throw new Error('Storage unavailable') }
  vi.stubGlobal('localStorage', { getItem: denied, setItem: denied })
  expect(() => rememberChapter('p', second.id, 'old')).not.toThrow()
  expect(lastWork(project)).toBe(first)
  expect(lastChapter('p', second)).toBe(second.chapters[2])
})

it('keeps documents in the same work independent and reads their exact document IDs', () => {
  storage()
  const a = { ...first, documentId: 'document-a' }
  const b = { ...first, documentId: 'document-b' }
  const siblings = { ...project, works: [a, b] }
  rememberChapter('p', a.documentId, 'old')
  rememberChapter('p', b.documentId, 'tie')
  expect(lastWork(siblings)).toBe(b)
  expect(lastChapter('p', a).id).toBe('old')
  expect(lastChapter('p', b).id).toBe('tie')
})
