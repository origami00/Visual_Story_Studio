import { expect, it } from 'vitest'
import { referenceGroups, type ScriptReferences } from './references'
import type { Element } from './model'

const source = { projectId: 'p', workId: 'w', documentId: 's', revision: 3 }
const scene: Element = { key: 'heading', kind: 'scene_heading', text: '桥头', scene: { number: '8A' } }
function sample(): ScriptReferences {
  return {
    ...source, levelId: 'scene-level', inspect() {},
    placements: [{ headingKey: scene.key, documentNodeLinkId: 'script-link', nodeId: 'n2' }],
    structure: {
      workId: 'w', revision: 11, documentId: 'novel', documentRevision: 16, templateId: 'tpl',
      templates: [{ id: 'tpl', levels: [{ id: 'scene-level' }] }],
      nodes: ['n1', 'n2', 'n3'].map(id => ({ id, levelId: 'scene-level', title: '桥头', archived: id === 'n3', revision: 7 })),
      links: ['c1', 'c2', 'c3'].map((chapterId, i) => ({
        id: 'link-' + chapterId, nodeId: i ? 'n2' : 'n1', documentId: 'novel',
        chapterId, variantId: 'v', chapterTitle: '桥头', chapterArchived: i === 2,
      })),
    },
  }
}

it('uses verified placement keys, never a scene number, a repeated title, or position', () => {
  const refs = sample()
  const groups = referenceGroups(source, scene, refs)!
  expect(groups).toHaveLength(1)
  expect(groups[0].node.target).toEqual({
    ...source, headingKey: 'heading', documentNodeLinkId: 'script-link', nodeId: 'n2', nodeRevision: 7,
    levelId: 'scene-level', templateId: 'tpl', structureRevision: 11,
  })
  expect(groups[0].chapters[0].target?.chapter).toEqual({
    linkId: 'link-c2', documentId: 'novel', documentRevision: 16, chapterId: 'c2', variantId: 'v',
  })
  expect(groups[0].chapters[1].target).toBeUndefined()
  expect(referenceGroups(source, { ...scene, text: '旧站', scene: { number: '9' } }, refs)).toEqual(groups)
  expect(referenceGroups(source, { ...scene, key: 'other' }, refs)).toEqual([])
  expect(referenceGroups(source, { ...scene, kind: 'action' }, refs)).toEqual([])
})

it('allows standalone headings, multiple links and repeated headings without reviving archived nodes', () => {
  const refs = sample()
  expect(referenceGroups(source, scene, { ...refs, placements: [] })).toEqual([])
  const another = { headingKey: scene.key, nodeId: 'n1', documentNodeLinkId: 'link-b' }
  refs.placements = [...refs.placements, another, { ...another, nodeId: 'n3', documentNodeLinkId: 'link-c' }]
  const groups = referenceGroups(source, scene, refs)!
  expect(groups.map(group => group.node.target.nodeId)).toEqual(['n2', 'n1'])
  expect(groups[1].chapters[0].target?.chapter?.chapterId).toBe('c1')
  refs.placements = [...refs.placements, another]
  expect(referenceGroups(source, scene, refs)).toBeUndefined()
})

it('refuses stale revisions, cross-work projections, stale templates and ambiguous chapter identities', () => {
  const refs = sample()
  for (const change of [{ projectId: 'p2' }, { workId: 'w2' }, { documentId: 'other' }, { revision: 4 }])
    expect(referenceGroups({ ...source, ...change }, scene, refs)).toBeUndefined()
  const view = refs.structure
  for (const change of [
    { workId: 'w2' }, { templateId: null }, { documentId: source.documentId }, { revision: NaN },
    { templates: [...view.templates, ...view.templates] },
    { nodes: [...view.nodes, ...view.nodes] },
    { links: [...view.links, ...view.links] },
    { links: [{ ...view.links[1], documentId: 'elsewhere' }] },
    { links: [{ ...view.links[1], chapterArchived: undefined as never }] },
  ]) expect(referenceGroups(source, scene, { ...refs, structure: { ...view, ...change } })).toBeUndefined()
  expect(referenceGroups(source, scene, { ...refs, levelId: 'other' })).toBeUndefined()
})
