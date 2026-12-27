import { editorText } from '../lineEndings'
import type { Project } from '../native'
import { hasSpeaker, isDialogue, speakerText, type Element } from '../screenplay/model'
import type { ScriptSnapshot } from '../screenplay/session'
import type { SearchNavigationTarget as Target } from './navigation'

interface Span { start: number; end: number }
export type ScriptLocation =
  | { kind: 'title'; range: Span | null }
  | { kind: 'line'; key: string; field: string; range: Span }

function stale(): never {
  throw new Error('剧本、段落或命中位置已变化，请重新搜索。')
}

function verifySpan(value: string | undefined, selection: NonNullable<Target['selection']>): Span {
  const { start, end, text } = selection
  if (typeof value !== 'string' || !Number.isSafeInteger(start) || !Number.isSafeInteger(end) ||
      start < 0 || end <= start || end - start !== text.length || editorText(value).slice(start, end) !== text) stale()
  return { start, end }
}

// Only address properties the inspector actually displays. An anonymous line
// may retain a private name that is intentionally absent from the controls.
function inspectorValue(line: Element, field: string): string | undefined {
  if (field === 'text') return line.text
  if (line.kind === 'scene_heading') {
    switch (field) {
      case 'scene/setting': return line.scene?.setting
      case 'scene/location': return line.scene?.location
      case 'scene/time': return line.scene?.time
      case 'scene/number': return line.scene?.number
    }
  }
  if (hasSpeaker(line.kind) && field === 'speech/characterNameSnapshot') {
    if (speakerText(line) !== line.speech?.characterNameSnapshot)
      throw new Error('原台本名与当前署名不一致或已隐藏，无法直接选中。请从文稿菜单核对剧本。')
    return line.speech?.characterNameSnapshot
  }
  if (isDialogue(line.kind)) {
    switch (field) {
      case 'speech/delivery': return line.speech?.delivery
      case 'speech/parenthetical': return line.speech?.parenthetical
      case 'speech/dialogueType': return line.speech?.dialogueType
    }
  }
  throw new Error('此剧本字段不能在当前编辑器中准确定位，请核对命中上下文。')
}

/** Bind the native DocumentItem to a single key in the freshly opened revision.
 * Never infer it from the title, element text or its current page number. */
export function screenplayLocation(project: Project, target: Target, script: ScriptSnapshot): ScriptLocation {
  const { context, selection } = target
  const documentId = context.documentId
  const entry = project.scripts?.find(item => item.documentId === documentId)
  if (!entry || entry.kind !== 'screenplay' || script.kind !== 'screenplay' || project.id !== target.projectId ||
      script.projectId !== target.projectId || entry.workId !== context.workId || script.workId !== entry.workId ||
      script.documentId !== documentId || script.revision !== context.documentRevision ||
      script.revision !== target.revision || target.occurrence != null || entry.title !== script.title) stale()

  if (target.kind === 'document') {
    if (target.id !== documentId || selection && selection.field !== 'title') stale()
    return { kind: 'title', range: selection ? verifySpan(script.title, selection) : null }
  }
  const key = context.screenplayKey
  if (target.kind !== 'text' || target.id !== context.chapterId || !context.blockId || !context.blockRevision ||
      !key || !!context.variantId !== !!context.nodeId) stale()
  const matches = script.lines.filter(line => line.key === key)
  if (matches.length !== 1) stale()
  const paragraph = context.screenplayParagraph
  if (paragraph != null && (!Number.isSafeInteger(paragraph) || script.lines[paragraph - 1] !== matches[0])) stale()
  const field = selection?.field ?? 'text'
  if (field !== 'text' && matches[0].readOnly) throw new Error('只读段落的属性无法定位，请核对命中上下文。')
  const range = selection ? verifySpan(inspectorValue(matches[0], field), selection) : { start: 0, end: 0 }
  return { kind: 'line', key, field, range }
}
