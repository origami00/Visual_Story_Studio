import { describe, expect, it } from 'vitest'
import type { Catalog, Variant } from '../variants/native'
import type { SearchNavigationTarget } from './navigation'
import { variantLocation } from './variantLocation'

const owner: Variant = {
  id: 'source', projectId: 'project', workId: 'work', nodeId: 'first', name: '同名🌊稿',
  revision: 7, nodeRevision: 10, text: '🌊\r\n船影', blockId: 'shared', blockRevision: 6,
  reference: false, ownerVariantId: 'source', isPrimary: true,
}
const reference: Variant = { ...owner, id: 'ref', nodeId: 'second', reference: true, revision: 1 }
const catalog: Catalog = {
  nodes: [owner, reference].map(v => ({ id: v.nodeId, title: '同一标题', revision: 10, variants: [v] })),
  relations: [],
}
const hit: SearchNavigationTarget = {
  projectId: 'project', kind: 'contentVariant', id: 'ref', occurrence: 'item', revision: 1,
  context: { workId: 'work', nodeId: 'second', variantId: 'ref', blockId: 'shared', blockRevision: 6 },
  selection: { field: 'text', start: 3, end: 5, text: '船影' }, sha256: 'hash', uri: 'uri',
}

describe('saved variant search', () => {
  it('targets the reference, retaining the owner and the original line endings', () => {
    expect(variantLocation('project', hit, catalog)).toBe('ref')
    expect(reference.text).toBe('🌊\r\n船影')
    expect(variantLocation('project', { ...hit, selection: null }, catalog)).toBe('ref')
  })
  it('distinguishes an exact name selection from a body occurrence', () => {
    const name = { ...hit, occurrence: null, context: { workId: 'work', nodeId: 'second', variantId: 'ref' },
      selection: { field: 'title', start: 2, end: 4, text: '🌊' } }
    expect(variantLocation('project', name, catalog)).toBe('ref')
    expect(() => variantLocation('project', { ...name, selection: hit.selection }, catalog)).toThrow()
    expect(() => variantLocation('project', { ...hit, selection: name.selection }, catalog)).toThrow()
  })
  it('rejects title or body lookalikes when the presentation, parent, scope or block changed', () => {
    for (const patch of [{ variantId: 'source' }, { workId: 'other' }, { nodeId: 'first' },
      { blockId: 'other' }, { blockRevision: 7 }, { screenplayKey: 'line' }, { documentId: 'doc' }])
      expect(() => variantLocation('project', { ...hit, context: { ...hit.context, ...patch } }, catalog)).toThrow()
    for (const change of [{ occurrence: null }, { id: 'source' }, { revision: 2 }, { projectId: 'other' }])
      expect(() => variantLocation('project', { ...hit, ...change }, catalog)).toThrow()
    for (const change of [{ start: -2 }, { start: 3.5 }, { end: 99 }, { text: '新稿' }, { field: 'description' }])
      expect(() => variantLocation('project', { ...hit, selection: { ...hit.selection!, ...change } }, catalog)).toThrow()
    const node = catalog.nodes[1]
    expect(() => variantLocation('project', hit, { ...catalog, nodes: [node, node] })).toThrow()
    expect(() => variantLocation('project', hit, { ...catalog, nodes: [{ ...node, variants: [reference, reference] }] })).toThrow()
  })
})
