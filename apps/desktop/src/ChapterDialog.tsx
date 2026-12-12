import { useId, useLayoutEffect, useRef, useState } from 'react'
import { chapterTitleError, nextChapterTitle, trimChapterTitle } from './chapterLabels'
import { editorText } from './lineEndings'
import type { ChapterAction, Work } from './native'
import { Dialog } from './UI'
import './chapter-dialog.css'

type Props = {
  work: Work
  kind: 'create' | 'rename' | 'split' | 'merge' | 'archive' | 'restore'
  id: string
  offset: number
  busy: boolean
  error: string
  close: () => void
  onEdit: () => void
  submit: (action: ChapterAction) => void
}

const labels = {
  create: ['新建章节', '创建章节'],
  rename: ['重命名章节', '保存名称'],
  split: ['从光标拆分', '拆分章节'],
  merge: ['合并到上一章？', '合并章节'],
  archive: ['移入回收站？', '移入回收站'],
  restore: ['恢复章节？', '恢复章节'],
}

export function ChapterDialog(props: Props) {
  const { work, kind, id, offset } = props
  const active = work.chapters.filter(chapter => !chapter.archived)
  const index = active.findIndex(chapter => chapter.id === id)
  const chapter = kind === 'restore' ? work.chapters.find(c => c.archived && c.id === id) : active[index]
  const previous = active[index - 1]
  function unavailable(reason: string) {
    return <Dialog title={labels[kind][0]} busy={props.busy} close={props.close} error={reason}>
      <div className="actions"><button data-initial disabled={props.busy} onClick={props.close}>取消</button></div>
    </Dialog>
  }
  if (!chapter) return unavailable('章节已变化，请关闭对话框后重新选择。')
  if (kind === 'archive' && active.length === 1) return unavailable('作品至少需要保留一个章节。')
  if (kind === 'merge' && !previous) return unavailable('没有可以合并的上一章。')
  if (kind === 'split') {
    const text = editorText(chapter.text)
    if (!Number.isInteger(offset) || offset <= 0 || offset >= text.length || /[\uDC00-\uDFFF]/.test(text[offset])) {
      return unavailable('请把光标放在正文中间的两个字符之间，再拆分章节。')
    }
  }

  // A save can refresh work.revision while this dialog is open. Keep the typed name on retry.
  return <ChapterForm key={`${work.id}:${id}:${kind}`} {...props} title={chapter.title} index={index} previous={previous?.title}/>
}

function ChapterForm({ work, kind, offset, busy, error, close, onEdit, submit, title, index, previous }:
  Props & { title: string; index: number; previous?: string }) {
  const named = kind === 'create' || kind === 'rename' || kind === 'split'
  const dangerous = kind === 'merge' || kind === 'archive'
  const [name, change] = useState(() => kind === 'rename' ? title : named ? nextChapterTitle(work.chapters) : '')
  const input = useRef<HTMLInputElement>(null)
  const cancel = useRef<HTMLButtonElement>(null)
  const composing = useRef(false)
  const hint = useId()
  const invalid = named ? chapterTitleError(name) : ''
  const disabled = busy || !!invalid || (kind === 'rename' && trimChapterTitle(name) === title)
  const [heading, action] = labels[kind]

  useLayoutEffect(() => { input.current?.select() }, [])
  useLayoutEffect(() => {
    if (!busy) (input.current ?? cancel.current)?.focus()
  }, [busy])

  function dismiss() {
    if (!busy && !composing.current) close()
  }
  function confirm() {
    if (disabled || composing.current) return
    if (kind === 'split') submit({ kind, title: name, offset })
    else if (kind === 'create' || kind === 'rename') submit({ kind, title: name })
    else submit({ kind })
  }
  const source = <ChapterName index={index} title={title}/>
  return <Dialog title={heading} close={dismiss} busy={busy} error={error}>
    {/* Keep Enter explicit. Native implicit form submission can also fire while picking an IME candidate. */}
    <div className="chapter-dialog" aria-busy={busy} onPointerDownCapture={e => {
      // Keep the button press from blurring the input and committing an unfinished candidate.
      if (composing.current && (e.target as HTMLElement).closest('button')) e.preventDefault()
    }} onKeyDown={e => {
      const editing = e.target === input.current
      if (composing.current || e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) {
        if (e.key === 'Escape' || !editing) e.preventDefault()
        return
      }
      if (e.repeat && (e.key === 'Enter' || e.code === 'Space' && !editing)) {
        e.preventDefault()
        return
      }
      if (editing && e.key === 'Enter') {
        e.preventDefault()
        if (!e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey) confirm()
      }
    }}>
      {named && <label className="form-row">
        <span>章节名称</span>
        <input ref={input} aria-label="章节名称" aria-describedby={hint} aria-invalid={!!invalid}
          autoComplete="off" placeholder="输入章节名称" disabled={busy} value={name}
          onCompositionStart={() => { composing.current = true; onEdit() }}
          onCompositionEnd={() => { composing.current = false }}
          onChange={e => { onEdit(); change(e.target.value) }}/>
      </label>}
      <div id={hint}>
        {!work.sectioned && <p className="form-hint chapter-compatibility">确认后，整个项目需要用章节版打开。如需保留分章前的文字，请先取消并另存副本。</p>}
        {invalid && <p className="danger" role="alert">{invalid}</p>}
        {kind === 'create' && <p className="form-hint">在{source}之后插入空白章节。</p>}
        {kind === 'rename' && <p className="form-hint">重命名{source}，正文和顺序保持不变。</p>}
        {kind === 'split' && <p className="form-hint">光标前的正文保留在{source}，光标后的正文移到新章节。</p>}
        {kind === 'merge' && <>
          <p>将{source}的正文接到上一章<ChapterName index={index - 1} title={previous!}/>的末尾。</p>
          <p className="form-hint">两章之间不加换行。原章移入回收站。恢复原章后，上一章仍会保留合并的文字。</p>
        </>}
        {kind === 'archive' && <p>将{source}移入回收站？正文会保留，可随时恢复。</p>}
        {kind === 'restore' && <p>将{source}放回章节列表并打开正文。</p>}
      </div>
      <div className="actions">
        <button type="button" data-initial ref={cancel} disabled={busy} onClick={dismiss}>取消</button>
        <button type="button" className={dangerous ? 'danger' : 'primary'} aria-describedby={hint}
          disabled={disabled} onClick={confirm}>{action}</button>
      </div>
    </div>
  </Dialog>
}

function ChapterName({ index, title }: { index: number; title: string }) {
  return <strong>{index >= 0 && <span>{String(index + 1).padStart(2, '0')}</span>}<bdi>{title}</bdi></strong>
}
