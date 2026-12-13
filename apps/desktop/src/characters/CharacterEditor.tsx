import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { checkReceipt, confirmedCharacter, makeCommand } from './commands'
import { CharacterError, type Directory } from './directory'
import { EditorFields, editFromForm, editTitle, type Editing } from './editorFields'
import type { CharacterCommand, CharacterProps, CharacterReceipt } from './types'

interface EditorProps {
  editing: Editing
  latest?: Directory
  commit?: CharacterProps['onCommit']
  onCancel: () => void
  onSaved: (characterId: string) => void
}

export function CharacterEditor({ editing, latest, commit, onCancel, onSaved }: EditorProps) {
  const { base, intent } = editing
  const [changed, setChanged] = useState(false)
  const [confirmCancel, confirm] = useState(false)
  const [request, setRequest] = useState<CharacterCommand>()
  const [receipt, setReceipt] = useState<CharacterReceipt>()
  const [failure, setFailure] = useState('')
  const [draftText, setDraftText] = useState<string>()
  const [locked, lock] = useState(false)
  const [busy, setBusy] = useState(false)
  const [ime, setIme] = useState(false)
  const dialog = useRef<HTMLDialogElement>(null)
  const composing = useRef<EventTarget | null>(null)
  const running = useRef(false)
  const finished = useRef(false)
  const form = useRef<HTMLFormElement>(null)
  const switched = !latest || latest.data.projectId !== base.data.projectId
  const stale = !switched && latest!.data.snapshot !== base.data.snapshot
  const disable = !commit || switched || locked || ime || busy || !!receipt || (stale && !request)
  const identity = intent.id && base.people.get(intent.id)

  useLayoutEffect(() => {
    const node = dialog.current!
    node.showModal()
    return () => node.close()
  }, [])

  useEffect(() => {
    if (!request || !receipt || !latest || switched || !stale || finished.current) return
    try {
      const id = confirmedCharacter(base, request, receipt, latest)
      finished.current = true
      onSaved(id)
    } catch (error) {
      setFailure(error instanceof CharacterError ? error.message : '无法确认已保存的资料。')
    }
  }, [base, request, receipt, latest, switched, stale, onSaved])

  function cancel() {
    if (running.current || composing.current) return
    if (changed || request) confirm(true)
    else onCancel()
  }
  function showDraft() {
    const inputs = form.current?.querySelectorAll<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>(
      'fieldset input:not([type=hidden]), fieldset textarea, fieldset select',
    )
    if (!inputs) return
    const lines = Array.from(inputs).flatMap(field => {
      if (!field.value) return []
      const label = field.getAttribute('aria-label') ?? field.labels?.[0]?.firstChild?.textContent
      const value = field instanceof HTMLSelectElement ? field.selectedOptions[0]?.textContent : field.value
      return label && value ? [label + '\n' + value] : []
    })
    setDraftText(lines.join('\n\n'))
  }

  async function submit() {
    if (disable || !form.current || !commit || composing.current || running.current) return
    let command = request
    if (!command) {
      try {
        command = makeCommand(base, editFromForm(editing, new FormData(form.current)), crypto.randomUUID())
      } catch (error) {
        setFailure(error instanceof CharacterError ? error.message : '无法读取人物资料。')
        return
      }
    }
    running.current = true
    setBusy(true)
    setRequest(command)
    setFailure('')
    confirm(false)
    try {
      const reply = await commit(structuredClone(command))
      checkReceipt(base, command, reply)
      setReceipt(structuredClone(reply))
    } catch (error) {
      const reason = error instanceof Error ? error.message : error
      if (reason === 'REVISION_CONFLICT' || reason === 'IDEMPOTENCY_KEY_REUSED') {
        lock(true)
        setFailure('资料版本或命令标识已冲突，请保留输入，核对项目后重新打开。')
      } else if (!request && ['COMMAND_INVALID', 'COMMAND_PERMISSION_DENIED', 'PROJECT_BUSY',
        'MIGRATION_SQL_FAILED', 'TARGET_NOT_FOUND'].includes(String(reason))) {
        setRequest(undefined)
        setFailure('服务未接受本次修改。请核对数据和权限后重试，输入已保留。')
      } else {
        setFailure('保存结果尚未确认。可用原命令重试，避免重复创建。')
      }
    } finally {
      running.current = false
      setBusy(false)
    }
  }

  return <dialog className="cast-dialog" ref={dialog} aria-label={editTitle(intent)}
    onCancel={event => { event.preventDefault(); cancel() }}
    onPointerDownCapture={event => {
      if (composing.current && (event.target as HTMLElement).closest('button,select')) {
        event.preventDefault()
        event.stopPropagation()
      }
    }}
    onCompositionStart={event => { composing.current = event.target; setIme(true) }}
    onCompositionEnd={event => {
      if (event.target === composing.current) { composing.current = null; setIme(false) }
    }}
    onKeyDown={event => {
      event.stopPropagation()
      if ((event.ctrlKey || event.metaKey) && event.code === 'KeyS') {
        event.preventDefault()
        if (!event.repeat && !event.nativeEvent.isComposing && event.nativeEvent.keyCode !== 229 &&
            !composing.current && !disable && !confirmCancel) form.current?.requestSubmit()
      }
    }}>
    <form ref={form} onSubmit={event => { event.preventDefault(); if (!confirmCancel) void submit() }}
      onChange={() => { setChanged(true); confirm(false) }}>
      <div className="cast-editor-head">
        <strong>{editTitle(intent)}</strong>
        {identity && <span>{identity.name}</span>}
      </div>
      <fieldset disabled={busy || !!request || locked} className="cast-editor-fields">
        <EditorFields {...editing}/>
      </fieldset>
      {switched || !commit ? <p role="alert">项目或编辑权限已经变化。已暂停写入，请保留输入。</p>
        : failure ? <p role="alert">{failure}</p>
        : receipt ? <p role="status">已收到回执，正在等待最新资料。</p>
        : stale && !request && <p role="alert">项目资料已更新，请先保留输入，再重新打开。</p>}
      {draftText !== undefined && <textarea className="cast-draft-copy" aria-label="可复制的人物输入"
        readOnly value={draftText} onFocus={event => event.currentTarget.select()}/>}
      {confirmCancel ? <div className="cast-editor-actions">
        <span>{request ? '关闭会丢弃本地输入，不会撤销可能已提交的修改。' : '放弃本次输入？'}</span>
        <button type="button" onClick={() => confirm(false)}>返回表单</button>
        <button type="button" disabled={busy || ime} onClick={onCancel}>确认放弃</button>
      </div> : <div className="cast-editor-actions">
        {(failure || stale || !commit || switched) && <button type="button" disabled={busy || ime}
          onClick={showDraft}>查看可复制输入</button>}
        <button type="button" disabled={busy || ime} onClick={cancel}>取消</button>
        <button className="cast-primary" type="submit" disabled={disable}>
          {busy ? '正在保存…' : receipt ? '等待确认' : request && !locked ? '重试原命令'
            : intent.type === 'leaveWork' ? '确认退出作品' : intent.type === 'endRelation' ? '确认结束关系' : '保存'}
        </button>
      </div>}
    </form>
  </dialog>
}
