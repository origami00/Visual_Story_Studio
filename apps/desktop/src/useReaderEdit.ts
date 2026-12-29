import { useLayoutEffect, useRef, type RefObject } from 'react'
import { editorText } from './lineEndings'
import { native, type Work } from './native'
import { revealOffsets } from './revealOffsets'
import { verifyReaderLocation, type ReaderLocation } from './readerEdit'
import type { Writer } from './useWriter'

export type ReaderEdit = (work: Work, target: ReaderLocation, current: () => boolean) => Promise<void>
type Pending = ReaderLocation & { projectId: string; documentId: string; workId: string; view: number }

// Both a reading passage and a checked export can lead back to the editor.
// Apply a selection only after the actual editor for this view is writable.
export function useEditorReveal(writer: Writer, field: RefObject<HTMLTextAreaElement | null>) {
  const pending = useRef<Pending | null>(null)

  useLayoutEffect(() => {
    const target = pending.current
    if (!target || writer.busy) return
    const show = () => {
      if (pending.current !== target) return
      pending.current = null
      const current = writer.currentDocument()
      const area = field.current
      const matches = () => area?.isConnected && area.clientWidth && !area.closest('[hidden],[inert]') &&
        area.dataset.document === target.chapter.id && area.dataset.view === String(target.view) &&
        !writer.composing.current && !document.querySelector('dialog[open]') &&
        area.value === editorText(target.chapter.text)
      const fail = () => writer.fail('正文或编辑区已变化，未设置选区。请重新选择要修改的段落。')
      if (!area || !matches() || !current || current.projectId !== target.projectId ||
          current.work.id !== target.workId || current.work.documentId !== target.documentId ||
          current.view !== target.view || current.chapterId !== target.chapter.id) return fail()
      area.focus({ preventScroll: true })
      if (writer.field.current !== area || document.activeElement !== area || area.readOnly ||
          !matches()) return fail()
      revealOffsets(area, target.start, target.end)
    }
    // Desk can need one more layout pass to unmaximize a reference pane.
    if (field.current?.clientWidth) show()
    else {
      const frame = requestAnimationFrame(show)
      return () => cancelAnimationFrame(frame)
    }
  })

  return (work: Work, target: ReaderLocation) => {
    const doc = writer.currentDocument()!
    pending.current = { ...target, projectId: doc.projectId, workId: work.id, documentId: work.documentId, view: doc.view }
  }
}

export function useReaderEdit(writer: Writer, primary: RefObject<HTMLTextAreaElement | null>,
  blocked: boolean, activate: () => void): ReaderEdit {
  const reveal = useEditorReveal(writer, primary)
  return async (work, target, current) => {
    const project = writer.project
    if (writer.composing.current) throw new Error('请先完成输入法组词，再回正文修改。')
    if (!project || writer.busy || blocked || !current()) throw new Error('请先完成当前操作，再回正文修改。')
    let stale = false
    const ok = await writer.navigateDocument(async () => {
      const fresh = await native.refreshProject(project.id)
      if (!current() || writer.composing.current || document.querySelector('dialog[open]')) {
        throw new Error('阅读区已切换，请重新选择。')
      }
      try {
        verifyReaderLocation(project, fresh, work, target, writer.currentDocument())
      } catch (error) {
        stale = true
        throw error
      }
      return {project: fresh, documentId: work.documentId, chapterId: target.chapter.id}
    }, () => {
      reveal(work, target)
      activate()
    })
    if (!ok) throw new Error(stale ? '阅读内容已变化，请重新打开项目核对最新正文。'
      : '未能确认最新正文，已保留阅读位置。请核对保存状态后重试。')
  }
}
