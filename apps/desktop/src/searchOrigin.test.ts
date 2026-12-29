import { afterEach, expect, it, vi } from 'vitest'
import { captureSearchOrigin, verifySearchOrigin } from './searchOrigin'
import type { Project, Work } from './native'

const chapter = { id: 'item', title: '港口', archived: false, text: '海\r\n𠮷🌙\r潮', updatedAt: 2 }
const work: Work = {
  id: 'work', documentId: 'doc', title: '试写', revision: 2, updatedAt: 2, sectioned: true, chapters: [chapter],
}
const project: Project = { id: 'p', title: '合成', path: '', works: [work] }
function origin(start = 2, end = 6) {
  vi.stubGlobal('getComputedStyle', () => ({ fontFamily: 'sans-serif', fontSize: '16px', lineHeight: '24px' }))
  const field = { dataset: { document: chapter.id, view: '7' }, isConnected: true, value: '海\n𠮷🌙\n潮',
    closest: () => ({ dataset: { pane: 'script' } }),
    selectionStart: start, selectionEnd: end, selectionDirection: 'backward', clientWidth: 400, scrollTop: 9 }
  return captureSearchOrigin(project.id, work, chapter, 7, field as unknown as HTMLTextAreaElement)
}
afterEach(() => vi.unstubAllGlobals())

it('uses the visible LF text and UTF-16 positions, independent of other chapter revisions', async () => {
  const saved = origin()
  const refreshed = { ...work, revision: 3, chapters: [{ ...chapter, text: '海\n𠮷🌙\n潮' }] }
  expect(await verifySearchOrigin({ ...project, works: [refreshed] }, saved))
    .toMatchObject({ start: 2, end: 6, top: 9, direction: 'backward', pane: 'script' })
  expect(JSON.stringify(saved)).not.toContain('𠮷')
})

it('declines obsolete positions and offsets splitting a surrogate pair', async () => {
  for (const [start, end] of [[-1, 2], [3, 6], [2, 5], [6, 2], [6, 9]]) {
    expect(await verifySearchOrigin(project, origin(start, end))).toBeNull()
  }
  const altered = { ...work, chapters: [{ ...chapter, text: chapter.text.replace('潮', '风') }] }
  expect(await verifySearchOrigin({ ...project, works: [altered] }, origin())).toBeNull()
})

it('does not borrow the live editor if its binding is gone or its text cannot be verified', async () => {
  const hidden = captureSearchOrigin(project.id, work, chapter, 7, null)
  expect(await verifySearchOrigin(project, hidden)).toBeUndefined()
  const saved = origin()
  vi.stubGlobal('crypto', {})
  expect(await verifySearchOrigin(project, saved)).toBeNull()
  expect(await verifySearchOrigin(project, origin())).toBeNull()
})

it('checks the original identities even when no editor position was captured', async () => {
  const hidden = captureSearchOrigin(project.id, work, chapter, 7, null)
  for (const invalid of [{ projectId: 'p2' }, { workId: 'w2' }, { documentId: 'd2' }, { chapterId: 'c2' }]) {
    await expect(verifySearchOrigin(project, { ...hidden, ...invalid })).rejects.toThrow('已不可用')
  }
  const archived = { ...work, chapters: [{ ...chapter, archived: true }] }
  await expect(verifySearchOrigin({ ...project, works: [archived] }, hidden)).rejects.toThrow('已不可用')
})
