import type { Element } from './model'
import type { ScriptSnapshot } from './session'

// A structural subset of the host's StructureView, not another node or chapter
// store. The current chapter view and the screenplay are distinct documents.
interface StructureView {
  workId: string
  revision: number
  documentId: string
  documentRevision: number
  templateId: string | null
  templates: readonly { id: string; levels: readonly { id: string }[] }[]
  nodes: readonly { id: string; title: string; levelId: string; revision: number; archived: boolean }[]
  links: readonly {
    id: string; nodeId: string; documentId: string; chapterId: string; variantId: string
    chapterTitle: string; chapterArchived: boolean
  }[]
}

export interface ScriptReferences {
  projectId: string
  workId: string
  documentId: string
  revision: number
  levelId: string
  structure: StructureView
  // The native projection has already verified these screenplay placements.
  // A heading's label, number, order or location is never a relationship.
  placements: readonly { headingKey: string; documentNodeLinkId: string; nodeId: string }[]
  inspect: (target: ScriptReferenceTarget) => void
}
export interface ScriptReferenceTarget {
  projectId: string
  workId: string
  documentId: string
  revision: number
  headingKey: string
  documentNodeLinkId: string
  templateId: string
  levelId: string
  structureRevision: number
  nodeId: string
  nodeRevision: number
  chapter?: {
    linkId: string; documentId: string; documentRevision: number; chapterId: string; variantId: string
  }
}

type Source = Pick<ScriptSnapshot, 'projectId' | 'workId' | 'documentId' | 'revision'>
type Destination = { label: string; target?: ScriptReferenceTarget }
type ReferenceGroup = { node: Required<Destination>; chapters: Destination[] }

function validId(id: string) { return typeof id === 'string' && !!id.trim() && !id.includes('\0') }
function revisionIsValid(n: number) { return Number.isSafeInteger(n) && n >= 0 }
function unique(ids: string[]) { return ids.every(validId) && new Set(ids).size === ids.length }

// undefined means the host must refresh its projection. An empty array is an
// ordinary standalone screenplay heading without an outline binding.
export function referenceGroups(source: Source, line: Element, refs: ScriptReferences): ReferenceGroup[] | undefined {
  if (line.kind !== 'scene_heading') return []
  const { projectId, workId, documentId, revision } = source
  const { structure: view, levelId, placements } = refs
  if (refs.projectId !== projectId || refs.workId !== workId || refs.documentId !== documentId ||
      refs.revision !== revision || view.workId !== workId || !view.templateId ||
      !validId(view.documentId) || view.documentId === documentId ||
      !revisionIsValid(view.revision) || !revisionIsValid(view.documentRevision) || !validId(levelId)) return
  const current = view.templates.filter(template => template.id === view.templateId)
  if (current.length !== 1 || current[0].levels.filter(level => level.id === levelId).length !== 1) return
  const rows = placements.filter(p => p.headingKey === line.key)
  if (!unique(rows.map(p => p.documentNodeLinkId)) || !unique(view.nodes.map(n => n.id)) ||
      !unique(view.links.map(l => l.id))) return
  const nodes = new Map(view.nodes.map(node => [node.id, node]))
  const result: ReferenceGroup[] = []
  for (const row of rows) {
    const node = nodes.get(row.nodeId)
    if (!node || node.levelId !== levelId || !revisionIsValid(node.revision) || typeof node.title !== 'string' ||
        typeof node.archived !== 'boolean') return
    if (node.archived) continue
    const target: ScriptReferenceTarget = {
      projectId, workId, documentId, revision, headingKey: line.key,
      documentNodeLinkId: row.documentNodeLinkId, templateId: view.templateId, levelId,
      structureRevision: view.revision, nodeId: node.id, nodeRevision: node.revision,
    }
    const chapters: Destination[] = []
    for (const link of view.links) {
      if (link.nodeId !== node.id) continue
      if (link.documentId !== view.documentId || !validId(link.variantId) || !validId(link.chapterId) ||
          typeof link.chapterArchived !== 'boolean' || typeof link.chapterTitle !== 'string') return
      const label = link.chapterTitle || '未命名章节'
      chapters.push(link.chapterArchived ? { label: label + '（已归档）' } : {
        label,
        target: { ...target, chapter: {
          linkId: link.id, documentId: view.documentId, documentRevision: view.documentRevision,
          chapterId: link.chapterId, variantId: link.variantId,
        } },
      })
    }
    result.push({ node: { label: node.title || '未命名节点', target }, chapters })
  }
  return result
}
