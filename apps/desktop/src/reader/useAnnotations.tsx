import {deferredDialog} from '../deferredDialog'
import { useLayoutEffect, useState } from 'react'
import type { Writer } from '../useWriter'
import { revealSelection, type Destination } from './destinations'
import type { Span } from './paragraphs'
import type { AnnotationSnapshot } from './annotationApi'

const AnnotationPanel = deferredDialog('书签与批注', () => import('./AnnotationPanel').then(m => m.AnnotationPanel))

interface Binding {
  projectId: string
  workId: string
  documentId: string
}
interface OpenPanel extends Binding {
  chapterId: string
  selection: Span | null
  initial?: AnnotationSnapshot
}

function sameWork(writer: Writer, snapshot: Binding) {
  return writer.project?.id === snapshot.projectId && writer.work?.id === snapshot.workId &&
    writer.work.documentId === snapshot.documentId
}

// Mount once in the writing host. Include visible in the host's modal guard.
// onGuard protects unsaved notes during a native close request.
export function useAnnotations(writer: Writer, enterChapter: () => void, onGuard: (pending: boolean) => void) {
  const [panel, show] = useState<OpenPanel>()
  const [jump, request] = useState<{ binding: Binding; target: Destination }>()
  const { project, work, chapter, field, busy, composing, fail } = writer
  const visible = !!(panel && sameWork(writer, panel) && panel.chapterId === chapter?.id)

  function open() {
    const input = field.current
    if (!project || !work || !chapter || !input || busy || panel || writer.blockedExit ||
        document.querySelector('dialog[open]')) return
    if (!input.clientWidth) { fail('请先返回写作区选择正文，再打开书签与批注。'); return }
    if (composing.current) { fail('请先完成输入法组词，再打开书签与批注。'); return }
    if (input.dataset.document !== chapter.id || input.dataset.view !== String(writer.view)) return
    const selection = {start:input.selectionStart, end:input.selectionEnd}
    const value = input.value
    // Selecting the current chapter runs the same protected flush as switching
    // chapters but preserves the textarea, selection and native undo stack.
    void writer.selectChapter(chapter.id, () => {
      if (input !== field.current || input.value !== value || composing.current) {
        fail('正文选区已改变，请重新打开书签与批注。')
        return
      }
      show({projectId:project.id, workId:work.id, documentId:work.documentId, chapterId:chapter.id, selection})
    })
  }

  function locate(target: Destination) {
    if (!visible || !panel || busy || composing.current) return
    show(undefined)
    void writer.selectChapter(target.chapterId, () => {
      enterChapter()
      request({binding:panel, target})
    })
  }

  useLayoutEffect(() => {
    if (panel && !visible) show(undefined)
    if (!jump || busy) return
    const frame = requestAnimationFrame(() => {
      if (!sameWork(writer, jump.binding) || composing.current ||
          jump.target.chapterId !== chapter?.id || document.querySelector('dialog[open]') ||
          !revealSelection(field.current, jump.target)) {
        fail('正文或视图已变化，未自动选择文字。请重新定位。')
      }
      request(undefined)
    })
    return () => cancelAnimationFrame(frame)
  }, [panel,visible,jump,busy,project?.id,work?.id,work?.documentId,chapter?.id,field,composing,fail])

  const dialog = visible && panel && work ? <AnnotationPanel projectId={panel.projectId} work={work}
    chapterId={panel.chapterId} selection={panel.selection} initial={panel.initial} onLocate={locate}
    onClose={()=>show(undefined)} onGuard={onGuard}/> : null
  return { open, openSearch: (result: OpenPanel) => show(result), visible, dialog }
}
