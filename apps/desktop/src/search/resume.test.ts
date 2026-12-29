import { describe, expect, it, vi } from 'vitest'
import type { SearchHit, SearchPage } from './native'
import { available, hitIdentity, resumeResults, type SearchResume } from './resume'

const target = {
  projectId: 'project', kind: 'comment' as const, id: 'note', occurrence: null,
  context: { documentId: 'other-doc' }, revision: 1, sha256: 'digest', uri: 'uri',
  selection: { field: 'body', start: 3, end: 5, text: '潮声' },
}
const hit: SearchHit = {
  id: 'temporary', target, field: 'body', title: '同名',
  before: '又一夜', matched: '潮声', after: '响起。',
}
const other: SearchHit = { ...hit, id: 'other', target: { ...target, id: 'other-note' } }
const resume: SearchResume = {
  projectId: 'project', workId: 'work', documentId: 'doc', mode: 'literal',
  terms: { text: '潮声', work: 'selected-work', world: 'world', kind: 'comment' },
  offset: 50, identity: hitIdentity(hit),
}
const first: SearchPage = {
  requestId: 'new-request', snapshotId: 'new-snapshot', offset: 0, nextOffset: 50,
  capturedCount: 51, hits: [other], limited: false, skipped: 0,
  catalog: { works: [{ id: 'selected-work', title: '海' }], worlds: [{ id: 'world', title: '海' }], kinds: ['comment'] },
}
const fresh = { ...hit, id: 'new-hit' }
const second = { ...first, offset: 50, nextOffset: null, hits: [fresh] }
const detail = { hit: fresh, references: [], referencesLimited: false }
const live = () => true

describe('resume a project search without retaining a native snapshot', () => {
  it('binds a row to placement, revision, field and span, never a title, preview or lease', () => {
    expect(hitIdentity(fresh)).toBe(resume.identity)
    for (const value of ['temporary', hit.before, hit.title, hit.matched, hit.after])
      expect(resume.identity).not.toContain(value)
    for (const change of [{ projectId: 'other' }, { kind: 'text' as const }, { id: 'other' },
      { occurrence: 'other' }, { revision: 2 }, { sha256: 'edited' }, { selection: null },
      { selection: { ...target.selection, field: 'quote' } }, { selection: { ...target.selection, start: 12, end: 14 } }])
      expect(hitIdentity({ ...hit, target: { ...target, ...change } })).not.toBe(resume.identity)
    expect(hitIdentity({ ...hit, field: 'quote' })).not.toBe(resume.identity)
  })
  it('distinguishes paths to the same semantic result', () => {
    const step = { id: 'edge', target, relation: '关联', title: '海岸', context: '路线' }
    const reached = { ...hit, evidence: { seed: other, steps: [step] } }
    expect(hitIdentity(reached)).not.toBe(resume.identity)
    expect(hitIdentity({ ...hit, evidence: { seed: fresh, steps: [step] } })).not.toBe(hitIdentity(reached))
    expect(hitIdentity({ ...hit, evidence: { seed: other, steps: [{ ...step, id: 'edge-edited' }] } }))
      .not.toBe(hitIdentity(reached))
  })
  it('does not broaden a search when the saved filter is unavailable or has a namesake', () => {
    expect(available(resume.terms, first.catalog)).toBe(true)
    for (const removed of [{ works: [{ title: '海', id: 'other' }] }, { worlds: [] }, { kinds: [] }])
      expect(available(resume.terms, { ...first.catalog, ...removed })).toBe(false)
  })
  it('loads only the needed page and resolves using the fresh IDs', async () => {
    const api = { page: vi.fn(async () => second), resolve: vi.fn(async () => detail) }
    expect(await resumeResults(first, resume, api, live)).toEqual({ page: second, index: 0, detail })
    expect(api.page).toHaveBeenCalledWith('project', 'new-snapshot', 50)
    expect(api.resolve).toHaveBeenCalledWith('project', 'new-snapshot', 'new-hit')
  })
  it('finds the same row after a page shift and leaves a changed row unselected', async () => {
    const api = { page: vi.fn(async () => ({ ...second, hits: [other] })), resolve: vi.fn(async () => detail) }
    const moved = { ...first, hits: [other, fresh] }
    expect(await resumeResults(moved, resume, api, live)).toEqual({ page: moved, index: 1, detail })
    const shorter = { ...first, hits: [other, { ...hit, target: { ...target, revision: 2 } }],
      capturedCount: 2, nextOffset: null }
    expect(await resumeResults(shorter, resume, api, live)).toEqual({ page: shorter, index: -1, detail: null })
    expect(api.resolve).toHaveBeenCalledTimes(1)
    expect(api.page).toHaveBeenCalledTimes(1)
  })
  it('stops on cancellation, invalid snapshot provenance or a mismatched fresh resolution', async () => {
    let active = true
    const api = { page: vi.fn(async () => { active = false; return second }), resolve: vi.fn(async () => detail) }
    expect(await resumeResults(first, resume, api, () => active)).toBeUndefined()
    expect(api.resolve).not.toHaveBeenCalled()
    api.page.mockResolvedValueOnce({ ...second, snapshotId: 'different' })
    await expect(resumeResults(first, resume, api, live)).rejects.toThrow('重新搜索')
    expect(api.resolve).not.toHaveBeenCalled()
    api.resolve.mockResolvedValueOnce({ ...detail, hit: other })
    await expect(resumeResults(first, resume, api, live)).rejects.toThrow('重新搜索')
    active = true
    api.page.mockResolvedValueOnce(second)
    api.resolve.mockImplementationOnce(async () => { active = false; return detail })
    expect(await resumeResults(first, resume, api, () => active)).toBeUndefined()
  })
})
