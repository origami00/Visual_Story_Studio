import { useEffect,useMemo, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { clueCommand, validClueText, type ClueRequest } from './clues'
import type { ClueChange, SceneBoardData, SceneNode } from './types'
import './clues.css'

interface Props {
  initialClueId?:string
  board: SceneBoardData
  scenes: readonly SceneNode[]
  node: SceneNode
  text: string
  onTextChange: (text: string) => void
  onSelect: (id: string) => void
  onSubmit: (change: ClueChange) => void
  disabled: boolean
}

export function CluePanel({ board, scenes, node, text, onTextChange, onSelect, onSubmit, disabled,initialClueId }: Props) {
  const [all, setAll] = useState(!!initialClueId)
  const root=useRef<HTMLElement>(null)
  useEffect(()=>{if(!initialClueId)return;const row=root.current?.querySelector<HTMLElement>('[data-clue-id="'+CSS.escape(initialClueId)+'"]');row?.scrollIntoView({block:'center'});row?.focus({preventScroll:true})},[initialClueId,board.snapshot])
  const [choice, setChoice] = useState<{ snapshot: string, clueId: string, targetId: string }>()
  const composing = useRef(false)
  const labels = useMemo(() => new Map(scenes.map((scene, index) =>
    [scene.id, `第 ${index + 1} 场 · ${scene.title}`])), [scenes])
  const archived=useMemo(()=>new Map(board.archivedScenes?.map(scene=>[scene.id,scene.title+'（已归档）'])),[board.archivedScenes])
  const open = useMemo(() => board.clues.filter(clue => clue.targetId === null), [board.clues])
  const rows = all ? board.clues : open
  const selection = choice?.snapshot === board.snapshot ? choice : undefined
  const canAdd = !disabled && validClueText(text)
  const locked = disabled || !!text

  function submit(request: ClueRequest) {
    if (!disabled && !composing.current) onSubmit(clueCommand(board, request))
  }

  function add() {
    if (canAdd) submit({ kind: 'addClue', nodeId: node.id, text })
  }

  function jump(id: string, action: string) {
    const label=labels.get(id)??archived.get(id)
    return <button type="button" disabled={locked || archived.has(id)} onClick={() => onSelect(id)}
      title={label} aria-label={`${action} · ${label}`}>{label}</button>
  }

  return <section ref={root} className="sc-clues" aria-label="线索与伏笔">
    <div className="sc-clue-compose">
      <div className="sc-clue-source">
        <Icon name="pin" size={14} /> 记录在
        <strong title={labels.get(node.id)}>{labels.get(node.id)}</strong>
      </div>
      <textarea aria-label="线索内容" rows={2} placeholder="记下线索或伏笔…" value={text} disabled={disabled}
        onChange={event => onTextChange(event.currentTarget.value)}
        onCompositionStart={() => { composing.current = true }}
        onCompositionEnd={() => { composing.current = false }}
        onKeyDown={event => {
          event.stopPropagation()
          if (composing.current || event.nativeEvent.isComposing || event.keyCode === 229) return
          if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
            event.preventDefault()
            if (!event.repeat) add()
          }
        }} />
      <div className="sc-clue-submit">
        {text && <small>{validClueText(text) ? '先记录或清空内容，再切换场景。' : '请输入有效的线索内容。'}</small>}
        <kbd>Ctrl + Enter</kbd>
        <button type="button" className="sc-clue-primary" disabled={!canAdd} onClick={add}>
          <Icon name="plus" size={14} />记录线索
        </button>
      </div>
    </div>

    <div className="sc-clue-filters" role="group" aria-label="线索筛选">
      <button type="button" aria-pressed={!all} onClick={() => setAll(false)}>未回收 <span>{open.length}</span></button>
      <button type="button" aria-pressed={all} onClick={() => setAll(true)}>全部 <span>{board.clues.length}</span></button>
      {open.length > 0 && scenes.length < 2 && <small>添加另一场后即可回收。</small>}
    </div>

    {rows.length === 0 ? <p className="sc-clue-empty">
      {board.clues.length === 0 ? '尚未记录线索。' : '所有线索都已回收。'}
    </p> : <ul className="sc-clue-list">
      {rows.map(clue => {
        const picking = selection?.clueId === clue.id
        return <li key={clue.id} tabIndex={-1} data-clue-id={clue.id} data-located={clue.id===initialClueId}>
          <div className="sc-clue-copy">
            <span data-open={clue.targetId === null}>{clue.targetId === null ? '未回收' : '已回收'}</span>
            <p>{clue.text}</p>
          </div>
          <div className="sc-clue-links">
            {jump(clue.sourceId, '跳到伏笔场景')}
            {clue.targetId !== null && <>
              <Icon name="arrow" size={14} />{jump(clue.targetId, '跳到回收场景')}
            </>}
            {clue.targetId === null ?
              <button type="button" className="sc-clue-action" disabled={locked || scenes.length < 2}
                aria-expanded={picking} onClick={() => setChoice(picking ? undefined :
                  { snapshot: board.snapshot, clueId: clue.id, targetId: '' })}>
                {picking ? '取消' : '指定回收场'}
              </button> :
              <button type="button" className="sc-clue-action" disabled={locked}
                onClick={() => submit({ kind: 'reopenClue', clueId: clue.id })}>重新打开</button>}
          </div>
          {picking && <div className="sc-clue-target">
            <select aria-label="回收场景" value={selection.targetId} disabled={locked} autoFocus
              onChange={event => setChoice({ ...selection, targetId: event.currentTarget.value })}>
              <option value="">选择回收场景</option>
              {scenes.map(scene => scene.id !== clue.sourceId &&
                <option key={scene.id} value={scene.id}>{labels.get(scene.id)}</option>)}
            </select>
            <button type="button" className="sc-clue-primary" disabled={locked || !selection.targetId}
              onClick={() => submit({ kind: 'resolveClue', clueId: clue.id, targetId: selection.targetId })}>
              确认回收
            </button>
          </div>}
        </li>
      })}
    </ul>}
  </section>
}
