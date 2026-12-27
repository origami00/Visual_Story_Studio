import { editorText } from '../lineEndings'
import type { Catalog } from '../variants/native'
import type { SearchNavigationTarget } from './navigation'

function stale(): never {
  throw new Error('变体、所属节点或正文版本已变化，请重新搜索。')
}

/** The native catalog only supplies single-block novel variants. A reference
 * can share the owner's block, so the presentation ID must match as well.
 * The search host re-resolves the item occurrence before and after this read. */
export function variantLocation(projectId: string, target: SearchNavigationTarget, catalog: Catalog) {
  const { context, selection, occurrence } = target
  if (target.kind !== 'contentVariant' || projectId !== target.projectId || !context.workId ||
      !context.nodeId || context.variantId !== target.id || context.documentId || context.chapterId) stale()
  const nodes = catalog.nodes.filter(n => n.id === context.nodeId)
  if (nodes.length !== 1) stale()
  const node = nodes[0]
  if (context.screenplayKey || node.screenplays?.some(entry => entry.variantId === target.id))
    throw new Error('该变体属于节点剧本，请从对应的剧本文档或段落命中打开。')
  const variants = node.variants.filter(v => v.id === target.id)
  if (variants.length !== 1) stale()
  const current = variants[0]
  if (current.projectId !== projectId || current.workId !== context.workId ||
      current.nodeId !== context.nodeId || current.revision !== target.revision) stale()
  const body = occurrence != null
  if (body) {
    if (!occurrence || !context.blockId || context.blockId !== current.blockId ||
        context.blockRevision !== current.blockRevision) stale()
  } else if (context.blockId != null || context.blockRevision != null) stale()
  if (selection) {
    const { field, text, start, end } = selection
    if (field !== (body ? 'text' : 'title'))
      throw new Error('变体编辑器无法显示这个字段，请在搜索结果中查看上下文。')
    const view = editorText(body ? current.text : current.name)
    if (!Number.isSafeInteger(start) || !Number.isSafeInteger(end) || start < 0 ||
        end <= start || end - start !== text.length || view.slice(start, end) !== text) stale()
  }
  return current.id
}
