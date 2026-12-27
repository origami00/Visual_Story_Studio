import { describe, expect, it } from 'vitest'
import type { Work } from '../native'
import type { Annotation } from '../reader/annotationApi'
import { annotationLocation } from './annotationLocation'
import type { SearchNavigationTarget } from './navigation'

const chapter = { id: 'item', title: '远航', text: '🌊潮声\r\n潮声', archived: false, updatedAt: 1 }
const work: Work = { id: 'w', documentId: 'doc', title: '海', revision: 8,
  updatedAt: 1, sectioned: true, chapters: [chapter] }
const row: Annotation = {
  id: 'note', version: 3, kind: 'author_note', status: 'open', updatedAt: 1,
  body: '检查潮声', quote: '潮声', chapterId: 'item', start: 5, archived: false, readOnly: false,
}
const hit: SearchNavigationTarget = {
  projectId: 'p', kind: 'comment', id: 'note', revision: 3, occurrence: null, sha256: 'hash', uri: 'uri',
  context: { workId: 'w', documentId: 'doc', chapterId: 'item', documentRevision: 8 },
  selection: { field: 'body', start: 2, end: 4, text: '潮声' },
}

describe('saved bookmark and annotation search', () => {
  it('uses the stored anchor, even when an identical quote precedes it', () => {
    const rows = [{ ...row, start: 2, id: 'first' }, row]
    expect(annotationLocation('p', work, hit, rows)).toEqual({
      projectId: 'p', workId: 'w', documentId: 'doc', chapterId: 'item',
      selection: { start: 5, end: 7 }, initial: { rows, selectedId: 'note', expectedRevision: 8 },
    })
  })
  it('allows inspection of lost quotes without inventing a new selection', () => {
    const lost = { ...row, status: 'resolved' as const, start: null }
    expect(annotationLocation('p', work, { ...hit, selection: null }, [lost]).selection).toBeNull()
  })
  it('refuses another document, changed version, broken anchor or hidden note', () => {
    for (const patch of [{ workId: 'other' }, { documentId: 'other' }, { documentRevision: 9 }, { chapterId: null }])
      expect(() => annotationLocation('p', work, { ...hit, context: { ...hit.context, ...patch } }, [row])).toThrow()
    for (const patch of [{ id: 'other' }, { revision: 2 }, { occurrence: 'other' }, { projectId: 'other' }])
      expect(() => annotationLocation('p', work, { ...hit, ...patch }, [row])).toThrow()
    for (const changed of [{ ...row, quote: '潮水' }, { ...row, start: 1 }, { ...row, archived: true },
      { ...row, status: 'dismissed' as const }])
      expect(() => annotationLocation('p', work, hit, [changed])).toThrow()
    expect(() => annotationLocation('p', work, hit, [row, row])).toThrow()
    expect(() => annotationLocation('p', { ...work, chapters: [{ ...chapter, archived: true }] }, hit, [row])).toThrow()
  })
})
