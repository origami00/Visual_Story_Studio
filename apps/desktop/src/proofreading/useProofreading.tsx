import { useLayoutEffect, useRef, useState } from 'react'
import { captureViewport, restoreViewport, type Viewport } from '../Manuscript'
import { deferredDialog } from '../deferredDialog'
import { editorText } from '../lineEndings'
import { revealOffsets } from '../revealOffsets'
import type { Writer } from '../useWriter'
import type { Session } from './target'
import type { Passage } from './scan'

const ProofDialog = deferredDialog('文稿校对', () => import('./ProofDialog').then(m => m.ProofDialog))

// Only keep offsets and filters while working on this document. Closing the
// project or ending review drops the session. No local storage or body cache.
export function useProofreading(writer: Writer, enterChapter: () => void, openSuggestion: (body: string) => void) {
  const origin = useRef<{area: HTMLTextAreaElement; viewport: Viewport; view: number} | undefined>(undefined)
  const suggestion = useRef(openSuggestion)
  suggestion.current = openSuggestion
  const [visible, show] = useState(false)
  const [resume, remember] = useState<Session>()
  const [pending, queue] = useState<{target: Passage; text: string; note?: string}>()
  const {project,work,chapter} = writer
  const current = resume && resume.projectId === project?.id && resume.documentId === work?.documentId &&
    resume.workId === work.id ? resume : undefined

  useLayoutEffect(() => {
    if (resume && !current) remember(undefined)
  },[current,resume])

  useLayoutEffect(() => {
    if (visible || !origin.current) return
    // Closing a native dialog can collapse a previously selected range.
    // Restore only on dismissal, including after a missing tool chunk.
    const {area,viewport,view} = origin.current
    origin.current = undefined
    if (writer.busy || writer.composing.current || writer.field.current !== area || !chapter ||
        !area.isConnected || !area.clientWidth || area.readOnly || area.closest('[hidden],[inert]') ||
        document.querySelector('dialog[open]') || writer.view !== view || area.dataset.document !== chapter.id ||
        area.dataset.view !== String(view) || area.value !== editorText(chapter.text)) return
    if (document.activeElement === document.body) area.focus({preventScroll:true})
    restoreViewport(area,viewport)
  },[visible])

  function open() {
    if (!work || !project || !chapter || visible || writer.busy || writer.blockedExit || writer.composing.current) return
    const area = writer.field.current
    const from = area?.clientWidth ? {area, viewport:captureViewport(area), view:writer.view} : undefined
    void writer.enterOverview(() => {
      origin.current = from
      writer.markHistoryDialog(true)
      show(true)
    })
  }

  function close() {
    writer.markHistoryDialog(false)
    show(false)
    remember(undefined)
  }

  function locate(session: Session, target: Passage, text: string, note?: string) {
    writer.markHistoryDialog(false)
    show(false)
    origin.current = undefined
    remember(session)
    enterChapter()
    queue({target, text, note})
  }

  useLayoutEffect(() => {
    if (!pending || writer.busy) return
    const {target,text} = pending
    const frame = requestAnimationFrame(() => {
      queue(undefined)
      const area = writer.field.current
      const state = writer.currentDocument()
      const ready = () => current && state?.projectId === current.projectId && state.work.id === current.workId &&
        state.work.documentId === current.documentId && state.work.revision === current.revision &&
        state.chapterId === target.chapterId && chapter?.id === target.chapterId && editorText(chapter.text) === text &&
        !writer.composing.current && writer.saving.status === 'clean' && !document.querySelector('dialog[open]') &&
        area && area === writer.field.current && area.isConnected && area.clientWidth && !area.readOnly &&
        !area.closest('[inert],[hidden]') && area.dataset.document === target.chapterId &&
        area.dataset.view === String(state.view) && area.value === text
      if (ready()) area?.focus({preventScroll:true})
      if (!area || document.activeElement !== area || !ready()) {
        writer.fail('正文或编辑视图已变化，未选中文字。请重新校对。')
        return
      }
      revealOffsets(area,target.start,target.end)
      if (pending.note) {
        // Let the ordinary annotation editor own the draft and the save. Never
        // create an anchor if the selection was adjusted or its pane changed.
        if (area.selectionStart !== target.start || area.selectionEnd !== target.end || !ready()) {
          writer.fail('原文选区已改变，未新建批注。请重新选择。')
          return
        }
        suggestion.current(pending.note)
      }
    })
    return () => cancelAnimationFrame(frame)
  },[pending,writer.busy,writer.view,writer.saving.status,current,chapter])

  const dialog = visible && project && work && chapter &&
    <ProofDialog projectId={project.id} work={work} chapterId={chapter.id} writer={writer}
      resume={current} onLocate={locate} onClose={close}/>
  return {open,visible,dialog,canResume:!!current}
}
