import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { editorText } from './lineEndings'
import { readerLocation } from './readerRange'
import type { ReaderEdit } from './useReaderEdit'
import type { ReadingTransfer } from './workspaceWindows/transfer'
import type { Chapter, Work } from './native'
import { proseVariables } from './ProseStylePanel'
import { loadMark, readingKey, saveMark, type ProsePreferences, type ReadingMark, type ReadingMode } from './proseStyle'

interface Props {
  projectId: string
  work: Work
  currentId: string
  style: ProsePreferences
  slot?: 'main' | 'reference'
  onTransfer?: ReadingTransfer
  onEdit: ReaderEdit
}

const ChapterText = memo(function ChapterText({ chapter }: { chapter: Chapter }) {
  return <article className="reader-chapter" data-reader-id={chapter.id}>
    <h3>{chapter.title}</h3>
    {editorText(chapter.text).split('\n').map((line, index) =>
      <p key={index} className={/^\s/u.test(line) ? 'already-indented' : undefined}>{line || <br/>}</p>)}
  </article>
})

// The first visible line is anchored to a chapter and paragraph. Binary search
// keeps scroll handling independent of the number of paragraphs in a chapter.
function visibleMark(view: HTMLElement, mode: ReadingMode): ReadingMark | undefined {
  const chapters = view.children
  if (!chapters.length) return
  const top = view.getBoundingClientRect().top + view.clientTop
  let chapter = chapters[0] as HTMLElement
  for (let i = 1; i < chapters.length; i++) {
    const next = chapters[i] as HTMLElement
    if (next.getBoundingClientRect().top > top + 1) break
    chapter = next
  }
  let left = 0
  let right = chapter.children.length - 1
  while (left < right) {
    const mid = Math.ceil((left + right) / 2)
    if (chapter.children[mid].getBoundingClientRect().top <= top + 1) left = mid
    else right = mid - 1
  }
  const rect = chapter.children[left].getBoundingClientRect()
  return { id: chapter.dataset.readerId!, paragraph: left - 1, mode,
    fraction: Math.max(0, Math.min(1, (top - rect.top) / Math.max(1, rect.height))) }
}

function scrollToMark(view: HTMLElement, mark: ReadingMark) {
  const chapter = Array.from(view.children).find(el => (el as HTMLElement).dataset.readerId === mark.id)
  if (!chapter) return
  const element = chapter.children[Math.min(chapter.children.length - 1, mark.paragraph + 1)]
  const rect = element.getBoundingClientRect()
  const offset = mark.paragraph < 0 && mark.fraction === 0 ? chapter.getBoundingClientRect().top : rect.top
  view.scrollTop += offset - view.getBoundingClientRect().top - view.clientTop + rect.height * mark.fraction
}

function ReaderPane({ work, chapters, currentId, storageKey, legacyKey, name, follow, style, onTransfer, canMove, onEdit }: {
  work: Work; onEdit: ReaderEdit
  chapters: Chapter[]; currentId: string; storageKey: string; legacyKey: string; name: string; follow: boolean; style: ProsePreferences; onTransfer?:ReadingTransfer; canMove?:boolean
}) {
  const byId = useMemo(() => new Map(chapters.map((ch, i) => [ch.id, i])), [chapters])
  const [entry, setEntry] = useState(() => {
    // Older positions belonged to the whole work. Import one only into the
    // manuscript that still owns that chapter, leaving the old key untouched.
    let key = storageKey
    try {
      if (localStorage.getItem(key) === null) {
        const old = JSON.parse(localStorage.getItem(legacyKey) ?? 'null')
        if (typeof old?.id === 'string' && byId.has(old.id)) key = legacyKey
      }
    } catch { /* Storage is optional. */ }
    return loadMark(key, [...byId.keys()], currentId)
  })
  const [visibleId, setVisibleId] = useState(entry.id)
  const view = useRef<HTMLDivElement>(null)
  const mark = useRef(entry)
  const applied = useRef<ReadingMark | null>(null)
  const previousId = useRef(currentId)
  const timer = useRef<number>(undefined)
  const frame = useRef<number>(undefined)
  const center = byId.get(entry.id) ?? byId.get(currentId) ?? 0
  const continuous = entry.mode === 'continuous'
  const first = continuous ? Math.max(0, center - 3) : center
  const end = continuous ? Math.min(chapters.length, center + 5) : center + 1
  const active = byId.get(visibleId) ?? center
  const [editing, setEditing] = useState(false)
  const [problem, report] = useState('')
  const editingNow = useRef(false)
  const failedEdit = useRef<HTMLDivElement | null>(null)
  // Explicit jumps may leave the original chapter mounted in continuous mode.
  // Ordinary scroll and resize callbacks do not invalidate a pending edit.
  const navigation = useRef(0)

  // A frame can run after the save rejects but before React unlocks the
  // stage. Restore keyboard access when the failure is actually on screen.
  useLayoutEffect(() => {
    const element = failedEdit.current
    if (!element || editing) return
    failedEdit.current = null
    if (problem && view.current === element && document.activeElement === document.body &&
        !element.closest('[hidden],[inert]') && !document.querySelector('dialog[open]')) {
      element.focus({preventScroll:true})
    }
  }, [editing, problem])

  function clearSelection() {
    report('')
    const selected = window.getSelection()
    if (view.current && selected && (view.current.contains(selected.anchorNode) || view.current.contains(selected.focusNode))) {
      selected.removeAllRanges()
    }
  }

  function navigate(id: string, mode = entry.mode) {
    navigation.current++
    clearSelection()
    const next = { id, mode, paragraph: -1, fraction: 0 }
    mark.current = next
    setEntry(next)
    setVisibleId(id)
  }

  useLayoutEffect(() => {
    if (follow && previousId.current !== currentId && byId.has(currentId)) {
      previousId.current = currentId
      if (mark.current.id !== currentId) navigate(currentId)
    } else if (!byId.has(entry.id) && chapters[center]) {
      navigate(chapters[center].id)
    } else if (view.current) {
      if (applied.current !== entry) {
        if (frame.current !== undefined) {
          cancelAnimationFrame(frame.current)
          frame.current = undefined
        }
        mark.current = entry
        applied.current = entry
      }
      scrollToMark(view.current, mark.current)
    }
  }, [entry, currentId, byId, follow, center, chapters, style])

  useLayoutEffect(() => {
    const element = view.current!
    const observer = new ResizeObserver(() => {
      if (element.clientHeight) scrollToMark(element, mark.current)
    })
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  useEffect(() => () => {
    window.clearTimeout(timer.current)
    if (frame.current !== undefined) cancelAnimationFrame(frame.current)
    saveMark(storageKey, mark.current)
  }, [storageKey])

  function scroll() {
    if (frame.current !== undefined) return
    frame.current = requestAnimationFrame(() => {
      frame.current = undefined
      if (!view.current || !view.current.clientHeight) return
      const next = visibleMark(view.current, entry.mode)
      if (!next) return
      mark.current = next
      setVisibleId(next.id)
      window.clearTimeout(timer.current)
      timer.current = window.setTimeout(() => saveMark(storageKey, mark.current), 220)
      const index = byId.get(next.id) ?? center
      // Recenter before either edge. Only this small window mounts paragraph DOM.
      if (continuous && ((first > 0 && index === first) || (end < chapters.length && index >= end - 2))) {
        setEntry(next)
      }
    })
  }

  const [moving,setMoving]=useState(false)
  async function edit() {
    const element = view.current
    if (!element || !element.clientHeight || moving || editingNow.current) return
    const focused = element.parentElement?.contains(document.activeElement)
    const origin = navigation.current
    editingNow.current = true
    report('')
    try {
      const target = readerLocation(element, chapters)
      const article = Array.from(element.children).find(el => (el as HTMLElement).dataset.readerId === target.chapter.id)
      // The writer makes the entire stage inert while it saves and refreshes.
      // The selected article must stay mounted in this same visible pane.
      const current = () => navigation.current === origin && view.current === element && article?.parentElement === element &&
        element.isConnected && !!element.clientWidth && !!element.clientHeight && !element.closest('[hidden]')
      mark.current = visibleMark(element, entry.mode) ?? mark.current
      setEditing(true)
      await onEdit(work, target, current)
      clearSelection()
    } catch (error) {
      if (focused && navigation.current === origin) failedEdit.current = element
      report(error instanceof Error ? error.message : '无法回到正文，请重新选择。')
    } finally {
      editingNow.current = false
      setEditing(false)
    }
  }
  async function transfer(move:boolean){
    if(!onTransfer||moving||editingNow.current||(move&&!canMove)||!view.current)return
    const current=visibleMark(view.current,entry.mode)
    if(!current)return
    setMoving(true)
    try {await onTransfer(current,move)} finally {setMoving(false)}
  }

  return <section className="reader-pane" aria-label={name} aria-busy={moving || editing} inert={moving}>
    <div className="reader-tools" inert={editing}>
      <select aria-label={name + '模式'} value={entry.mode} onChange={e => {
        navigation.current++
        clearSelection()
        setEntry({ ...mark.current, mode: e.target.value as ReadingMode })
      }}>
        <option value="chapter">单章阅读</option><option value="continuous">连续阅读</option>
      </select>
      <select aria-label={name + '跳转章节'} value={chapters[active]?.id ?? ''} onChange={e => navigate(e.target.value)}>
        {chapters.map((ch, i) => <option key={ch.id} value={ch.id}>{i + 1} · {ch.title}</option>)}
      </select>
      <button aria-label={name + '上一章'} disabled={!active} onClick={() => navigate(chapters[active - 1].id)}>上一章</button>
      <button aria-label={name + '下一章'} disabled={active >= chapters.length - 1} onClick={() => navigate(chapters[active + 1].id)}>下一章</button>
      <button type="button" className="reader-edit" aria-label={name + '回正文修改'} aria-keyshortcuts="Control+Enter"
        title="修改选中的正文，未选择时从可见行开始　Ctrl+Enter"
        onMouseDown={e => e.preventDefault()} onClick={() => void edit()}>回正文修改</button>
      {onTransfer&&<>
        <button type="button" title="在独立窗口打开当前可见章节，保留此阅读区" onClick={()=>void transfer(false)}>另开此章</button>
        {canMove&&<button type="button" title="独立窗口读取此章后，关闭当前对照区域" onClick={()=>void transfer(true)}>移到独立窗口</button>}
      </>}
    </div>
    {problem && <div className="reader-problem" role="alert">{problem}</div>}
    <div ref={view} className="reader-scroll" tabIndex={0} role="region" aria-label={name + '正文'} onScroll={scroll}
      onPointerUp={() => report('')} onKeyDown={event => {
        if (event.key !== 'Enter' || !event.ctrlKey || event.altKey || event.shiftKey || event.metaKey) return
        event.preventDefault()
        event.stopPropagation()
        if (!event.repeat && !event.nativeEvent.isComposing && event.nativeEvent.keyCode !== 229) void edit()
      }}>
      {chapters.slice(first, end).map(ch => <ChapterText key={ch.id} chapter={ch}/>)}
    </div>
  </section>
}

export function ContinuousReader({ projectId, work, currentId, style, slot = 'main', onTransfer, onEdit }: Props) {
  const active = useMemo(() => work.chapters.filter(ch => !ch.archived), [work.chapters])
  const [compare, setCompare] = useState(false)
  const key = readingKey(projectId, work.id, slot + '.' + work.documentId)
  const legacy = readingKey(projectId, work.id, slot)
  const i = active.findIndex(ch => ch.id === currentId)
  const other = active[i + 1] ?? active[i - 1] ?? active[0]
  if (!active.length) return <p>本作品暂无可阅读章节。</p>
  return <section className="continuous-reader" style={proseVariables(style)} aria-label="作品阅读">
    <header><strong title={work.title}>{work.title}</strong>
      <button type="button" aria-pressed={compare} disabled={active.length < 2}
        onClick={() => setCompare(!compare)}>对照阅读</button></header>
    <div className="reader-panes" data-compare={compare && active.length > 1}>
      <ReaderPane key={key} name="主阅读区" work={work} onEdit={onEdit} chapters={active} currentId={currentId}
        storageKey={key} legacyKey={legacy} follow={true} style={style} onTransfer={onTransfer} canMove={slot==='reference'&&(!compare||active.length<2)}/>
      {compare && active.length > 1 && <ReaderPane key={key + '.compare'} name="对照阅读区" chapters={active}
        work={work} onEdit={onEdit} currentId={other.id} storageKey={key + '.compare'} legacyKey={legacy + '.compare'}
        follow={false} style={style} onTransfer={onTransfer}/>}
    </div>
  </section>
}
