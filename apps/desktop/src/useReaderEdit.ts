import { useLayoutEffect, useRef, type RefObject } from 'react'
import { editorText } from './lineEndings'
import { native, type Work } from './native'
import { revealOffsets } from './revealOffsets'
import { verifyReaderLocation, type ReaderLocation } from './readerEdit'
import type { Writer } from './useWriter'

export type ReaderEdit = (work: Work, target: ReaderLocation, current: () => boolean) => Promise<void>
type Pending = ReaderLocation & { projectId: string; documentId: string; workId: string; view: number; frames: number }

// Both a reading passage and a checked export can lead back to the editor.
// Apply a selection only after the actual editor for this view is writable.
export function useEditorReveal(writer: Writer, field: RefObject<HTMLTextAreaElement | null>) {
  const pending = useRef<Pending | null>(null)

  useLayoutEffect(() => {
    const target = pending.current
    if (!target || writer.busy) return
    let frame = 0
    const stop = () => {
      cancelAnimationFrame(frame)
      document.removeEventListener('keydown', interrupt, true)
      document.removeEventListener('pointerdown', interrupt, true)
    }
    function interrupt() {
      if (pending.current === target) pending.current = null
      stop()
    }
    const show = () => {
      if (pending.current !== target) return
      const current = writer.currentDocument()
      const area = field.current
      const fail = () => {
        interrupt()
        writer.fail('正文或编辑区已变化，未设置选区。请重新选择要修改的段落。')
      }
      if (!current || current.projectId !== target.projectId || writer.composing.current ||
          document.querySelector('dialog[open]') ||
          current.work.id !== target.workId || current.work.documentId !== target.documentId ||
          current.view !== target.view || current.chapterId !== target.chapter.id) return fail()
      // An overview, reader or maximized reference can still have a zero-
      // width manuscript until Desk receives the next ResizeObserver pass.
      if (!area?.isConnected || !area.clientWidth || area.closest('[hidden],[inert]')) {
        if (++target.frames > 8) return fail()
        frame = requestAnimationFrame(show)
        return
      }
      const matches = () => area.dataset.document === target.chapter.id &&
        area.dataset.view === String(target.view) && area.value === editorText(target.chapter.text)
      if (!matches()) return fail()
      interrupt()
      area.focus({ preventScroll: true })
      if (writer.field.current !== area || document.activeElement !== area || area.readOnly ||
          writer.composing.current || document.querySelector('dialog[open]') || !matches()) return fail()
      revealOffsets(area, target.start, target.end)
    }
    show()
    if (frame) {
      // A newer user action always owns the caret.
      document.addEventListener('keydown', interrupt, true)
      document.addEventListener('pointerdown', interrupt, true)
      return stop
    }
  })

  return (work: Work, target: ReaderLocation) => {
    const doc = writer.currentDocument()!
    pending.current = { ...target, projectId: doc.projectId, workId: work.id, documentId: work.documentId, view: doc.view, frames: 0 }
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
