import { isCaretBoundary } from './lineLocation'
import { editorText } from './lineEndings'
import type { Chapter, Project, Work } from './native'
import { lineOffsets } from './workspaceWindows/transfer'

export interface ReaderLocation {
  chapter: Chapter
  start: number
  end: number
}

const changed = '阅读内容已变化，请核对最新正文后重新选择。'
const invalid = '请在当前阅读区内选择同一章的正文，不要包含章名。'

function lineNumber(article: Element, paragraph: Element) {
  // The title precedes one <p> per LF line, including blank and trailing lines.
  if (paragraph.tagName !== 'P' || paragraph.parentElement !== article) throw new Error(invalid)
  return Array.prototype.indexOf.call(article.children, paragraph) - 1
}

function edge(node: Node, offset: number, start: boolean) {
  const element = node instanceof Element ? node : node.parentElement
  const article = element?.closest<HTMLElement>('article[data-reader-id]')
  if (!article) throw new Error(invalid)
  const p = element === article ? article.children[start ? offset : offset - 1] : element?.closest('p')
  if (!p) throw new Error(invalid)
  const line = lineNumber(article, p)
  if (node instanceof Text && node.parentElement === p && p.childNodes.length === 1) {
    return {article, line, column: offset}
  }
  if (node !== article && node !== p && element?.tagName !== 'BR') throw new Error(invalid)
  const atStart = node === article ? start : offset === 0
  return {article, line, column: atStart ? 0 : (p.textContent ?? '').length}
}

function source(chapters: Chapter[], article: HTMLElement) {
  const chapter = chapters.find(c => c.id === article.dataset.readerId && !c.archived)
  if (!chapter) throw new Error(changed)
  return chapter
}

// Browser Selection.toString() includes presentation-dependent paragraph
// breaks. Translate the two DOM endpoints instead, retaining the actual LFs.
function selectionLocation(view: HTMLElement, chapters: Chapter[], range: Range): ReaderLocation {
  if (!view.contains(range.startContainer) || !view.contains(range.endContainer)) throw new Error(invalid)
  const first = edge(range.startContainer, range.startOffset, true)
  const last = edge(range.endContainer, range.endOffset, false)
  if (first.article !== last.article) throw new Error('选区跨越章节，请每次只选择一章的正文。')
  if (first.article.parentElement !== view || first.line > last.line) throw new Error(invalid)
  const chapter = source(chapters, first.article)
  const text = editorText(chapter.text)
  const offsets = lineOffsets(text, first.line)
  if (!offsets || first.column > offsets[1] - offsets[0]) throw new Error(changed)
  const start = offsets[0] + first.column
  let cursor = offsets[0]
  for (let line = first.line; line <= last.line; line++) {
    const p = first.article.children[line + 1]
    const content = p.textContent ?? ''
    if (p.tagName !== 'P' || !text.startsWith(content, cursor) ||
        (cursor + content.length !== text.length && text[cursor + content.length] !== '\n')) throw new Error(changed)
    if (line < last.line) cursor += content.length + 1
    else if (last.column > content.length) throw new Error(changed)
  }
  const end = cursor + last.column
  if (start > end) throw new Error(invalid)
  if (!isCaretBoundary(text, start) || !isCaretBoundary(text, end)) {
    throw new Error('选区边界在组合字符中间，请完整选中字符后重试。')
  }
  return {chapter, start, end}
}

// Measure a single character at a time. A long paragraph may wrap over many
// screens and its character widths need not be uniform.
function visibleColumn(p: Element, top: number, bottom: number) {
  const node = p.firstChild
  const rect = p.getBoundingClientRect()
  if (!(node instanceof Text)) return rect.top + rect.height / 2 >= top ? 0 : undefined
  const range = document.createRange()
  let lo = 0, hi = rect.top >= top - 1 ? 0 : node.length
  while (lo < hi) {
    const mid = Math.floor((lo + hi) / 2)
    range.setStart(node, mid)
    range.setEnd(node, mid + 1)
    const box = range.getBoundingClientRect()
    if (box.top + box.height / 2 < top) lo = mid + 1
    else hi = mid
  }
  // The first paragraph's line box can still be visible below its final
  // glyph. Continue into the next paragraph instead of selecting its end.
  if (lo === node.length) return
  range.setStart(node, lo)
  range.setEnd(node, lo + 1)
  if (range.getBoundingClientRect().top >= bottom) return
  // A glyph may cover multiple UTF-16 units, including a ZWJ sequence.
  if (lo > 0 && !isCaretBoundary(node.data, lo)) {
    throw new Error('无法核对可见行的字符边界，请选中要修改的正文。')
  }
  return lo
}

function visibleLocation(view: HTMLElement, chapters: Chapter[]): ReaderLocation {
  const top = view.getBoundingClientRect().top + view.clientTop
  const bottom = top + view.clientHeight
  for (const article of view.children) {
    if (!(article instanceof HTMLElement) || article.getBoundingClientRect().bottom <= top) continue
    let lo = 1, hi = article.children.length
    while (lo < hi) {
      const mid = Math.floor((lo + hi) / 2)
      if (article.children[mid].getBoundingClientRect().bottom <= top + 1) lo = mid + 1
      else hi = mid
    }
    for (let i = lo; i < article.children.length; i++) {
      const p = article.children[i]
      if (p.getBoundingClientRect().top >= bottom) break
      const column = visibleColumn(p, top, bottom)
      if (column === undefined) continue
      const chapter = source(chapters, article)
      const text = editorText(chapter.text)
      const offsets = lineOffsets(text, lineNumber(article, p))
      if (!offsets || text.slice(...offsets) !== p.textContent) throw new Error(changed)
      const start = offsets[0] + column
      if (!isCaretBoundary(text, start)) throw new Error(changed)
      return {chapter, start, end: start}
    }
  }
  throw new Error('请先滚动到要修改的正文。')
}

export function readerLocation(view: HTMLElement, chapters: Chapter[]): ReaderLocation {
  const selection = window.getSelection()
  if (selection && !selection.isCollapsed && selection.rangeCount) {
    const range = selection.getRangeAt(0)
    const inReader = (node: Node) => (node instanceof Element ? node : node.parentElement)?.closest('.reader-scroll')
    if (range.intersectsNode(view) || inReader(range.startContainer) || inReader(range.endContainer)) {
      return selectionLocation(view, chapters, range)
    }
  }
  return visibleLocation(view, chapters)
}

// A pending save can advance the local revision before the native refresh.
// Compare against the now-saved active work, but never retarget a changed
// passage, an archived chapter, or a different same-titled document.
export function verifyReaderLocation(project: Project, fresh: Project, selected: Work, target: ReaderLocation,
  current: {projectId: string; work: Work; chapterId: string} | undefined) {
  if (!current || current.projectId !== project.id || fresh?.id !== project.id || fresh.path !== project.path ||
      fresh.drafts?.length || fresh.creativeDrafts?.length || !Array.isArray(fresh.works)) throw new Error(changed)
  const verify = (work: Work, chapter: Chapter | undefined) => {
    const matches = fresh.works.filter(item => item.documentId === work.documentId)
    const disk = matches[0]
    const chapters = disk?.chapters.filter(c => c.id === chapter?.id)
    const found = chapters?.[0]
    if (matches.length !== 1 || !chapter || chapter.archived || disk.id !== work.id ||
        disk.revision !== work.revision || disk.title !== work.title || chapters?.length !== 1 ||
        found?.archived || found?.text !== chapter.text || found.title !== chapter.title) throw new Error(changed)
  }
  verify(current.work, current.work.chapters.find(c => c.id === current.chapterId))
  const active = current.work.documentId === selected.documentId ? current.work : selected
  if (active.id !== selected.id || active.revision < selected.revision) throw new Error(changed)
  verify(active, target.chapter)
}
