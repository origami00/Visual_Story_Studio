import { useLayoutEffect, useRef, type RefObject } from 'react'
import { editorText } from './lineEndings'
import { native, type Work } from './native'
import { revealSelection } from './reader/destinations'
import { verifyReaderLocation, type ReaderLocation } from './readerEdit'
import type { Writer } from './useWriter'

export type ReaderEdit = (work: Work, target: ReaderLocation, current: () => boolean) => Promise<void>
type Pending = ReaderLocation & { projectId: string; documentId: string; workId: string; view: number }

function position(area: HTMLTextAreaElement, target: ReaderLocation) {
  const {chapter, start, end} = target
  const quote = area.value.slice(start, end)
  if (quote.trim()) {
    return revealSelection(area, { chapterId: chapter.id, start, quote, editorText: area.value })
  }
  // The annotation helper deliberately refuses empty/whitespace-only quotes.
  // A reading location may be a caret, a blank line or the very end of a book.
  area.setSelectionRange(start, end, 'backward')
  const mirror = area.parentElement?.querySelector<HTMLElement>('.prose.mirror')
  if (mirror) {
    const ruler = mirror.cloneNode(false) as HTMLElement
    const node = document.createTextNode(area.value + '\u200b')
    ruler.style.width = area.clientWidth + 'px'
    ruler.append(node)
    mirror.after(ruler)
    try {
      const range = document.createRange()
      range.setStart(node, start)
      range.setEnd(node, start + (node.data.codePointAt(start)! > 0xffff ? 2 : 1))
      const top = range.getBoundingClientRect().top - ruler.getBoundingClientRect().top
      area.scrollTop = Math.max(0, top - area.clientHeight * .3)
    } finally { ruler.remove() }
  }
  return true
}

export function useReaderEdit(writer: Writer, primary: RefObject<HTMLTextAreaElement | null>,
  blocked: boolean, activate: () => void): ReaderEdit {
  const pending = useRef<Pending | null>(null)

  useLayoutEffect(() => {
    const target = pending.current
    if (!target || writer.busy) return
    const show = () => {
      if (pending.current !== target) return
      pending.current = null
      const current = writer.currentDocument()
      const area = primary.current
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
          !matches() || !position(area, target)) return fail()
      area.dispatchEvent(new Event('select', {bubbles: true}))
    }
    // Desk can need one more layout pass to unmaximize a reference pane.
    if (primary.current?.clientWidth) show()
    else {
      const frame = requestAnimationFrame(show)
      return () => cancelAnimationFrame(frame)
    }
  })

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
      const doc = writer.currentDocument()!
      pending.current = {...target, projectId: project.id, workId: work.id, documentId: work.documentId, view: doc.view}
      activate()
    })
    if (!ok) throw new Error(stale ? '阅读内容已变化，请重新打开项目核对最新正文。'
      : '未能确认最新正文，已保留阅读位置。请核对保存状态后重试。')
  }
}
