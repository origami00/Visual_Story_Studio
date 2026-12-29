import type { SearchApi, SearchCatalog, SearchHit, SearchPage, SearchScope } from './native'
import type { SearchKind, SearchMode, SearchNavigationTarget } from './navigation'

export interface SearchTerms {
  text: string
  work: string
  world: string
  kind: SearchKind | ''
}

// One bookmark per open project and window, held by the shell in memory only.
// Keep the source scope so returning from the second hit still opens the original
// manuscript. Never retain a native lease, preview text, reference list or target.
export interface SearchResume extends SearchScope {
  mode: SearchMode
  terms: SearchTerms
  offset: number
  identity: string
}

export const pageSize = 50

export function available(terms: SearchTerms, catalog: SearchCatalog) {
  return (!terms.work || catalog.works.some(w => w.id === terms.work)) &&
    (!terms.world || catalog.worlds.some(w => w.id === terms.world)) &&
    (!terms.kind || catalog.kinds.includes(terms.kind))
}

function placement(target: SearchNavigationTarget) {
  const { projectId, kind, id, occurrence, revision, sha256, selection } = target
  return [projectId, kind, id, occurrence, revision, sha256, selection?.field, selection?.start, selection?.end]
}

// Hit UUIDs change on every search. A record may match several fields, and the
// same semantic destination can be reached by another seed or a changed edge.
// Each native step ID binds the edge, context, destination revision and digest.
export function hitIdentity({ field, target, evidence }: SearchHit) {
  return JSON.stringify([field, placement(target), evidence && placement(evidence.seed.target),
    evidence?.steps.map(step => step.id)])
}

// Check the old page first. If another match shifted the row across a page
// boundary, search the remaining pages of this fresh, bounded capture. Even
// when a page looks identical only a fresh resolve may populate the preview.
export async function resumeResults(first: SearchPage, previous: SearchResume,
  api: Pick<SearchApi, 'page' | 'resolve'>, active: () => boolean) {
  const { projectId, identity, offset } = previous
  const { snapshotId, requestId, capturedCount } = first
  const pages = Math.max(1, Math.ceil(capturedCount / pageSize))
  const saved = Math.min(offset, (pages - 1) * pageSize)
  const offsets = new Set([saved, ...Array.from({ length: pages }, (_, i) => i * pageSize)])
  let fallback = first
  for (const start of offsets) {
    if (!active()) return
    const page = start === 0 ? first : await api.page(projectId, snapshotId, start)
    if (!active()) return
    if (page.snapshotId !== snapshotId || page.requestId !== requestId || page.offset !== start)
      throw new Error('搜索结果已更换，请重新搜索。')
    if (start === saved) fallback = page
    const index = page.hits.findIndex(hit => hitIdentity(hit) === identity)
    if (index === -1) continue
    const hit = page.hits[index]
    const detail = await api.resolve(projectId, snapshotId, hit.id)
    if (!active()) return
    if (detail.hit.id !== hit.id || hitIdentity(detail.hit) !== identity)
      throw new Error('上次的命中已变化，请重新搜索。')
    return { page, index, detail }
  }
  return { page: fallback, index: -1, detail: null }
}
