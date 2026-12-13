import { useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { Icon } from '../Icons'
import { explain } from '../native'
import { indexScenes } from './catalog'
import { validateClues } from './clues'
import { CluePanel } from './CluePanel'
import { editScene, sceneFields } from './draft'
import { orderScenes, moveScene } from './order'
import { SceneCards } from './SceneCards'
import { SceneInspector } from './SceneInspector'
import type {
  ChapterLink, SceneBoardData, SceneCommand, SceneFields, SceneJump, SceneScope, SceneView,
} from './types'
import './board.css'

export interface SceneBoardProps {
  initialNodeId?:string
  initialClueId?:string
  data: SceneBoardData
  /** Resolve after durable acceptance. Publish a fresh data.snapshot, including on retry. */
  onCommit?: (command: SceneCommand) => Promise<void>
  /** Block closing, unmounting, switching work or replacing the pane while protected. */
  onProtectedChange?: (value: boolean) => void
  onJump?: SceneJump
  onChapter?: (link: ChapterLink) => void
  renderAssociations?: (nodeId:string,disabled:boolean) => ReactNode
}

type Draft = { base: SceneBoardData, nodeId: string } &
  ({ kind: 'fields', fields: SceneFields } | { kind: 'clue', text: string })
type Submission = { base: SceneBoardData, acknowledged: boolean }

function sameScope(a: SceneScope, b: SceneScope) {
  return a.projectId === b.projectId && a.workId === b.workId && a.templateId === b.templateId
}

function recoveryText(draft: Draft) {
  if (draft.kind === 'clue') return draft.text
  const { base, fields: f } = draft
  function names(ids: readonly string[], items: SceneBoardData['characters']) {
    const label = new Map(items.map(item => [item.id, item.name]))
    return ids.map(id => label.get(id) ?? id).join('、')
  }
  return [
    f.title, f.summary, ['时间', f.time], ['地点', f.place], ['目标', f.goal], ['冲突', f.conflict],
    ['结果', f.outcome], ['状态', base.statuses.find(state => state.id === f.status)?.name],
    ['进度', f.progress + '%'], ['出场人物', names(f.characterIds, base.characters)],
    ['关联事件', names(f.eventIds, base.events)], ['关联正文', names(f.documentIds, base.documents)],
  ].map(field => typeof field === 'string' ? field : field[1] && field.join(' · ')).filter(Boolean).join('\n\n')
}

function prepare(data: SceneBoardData) {
  try {
    const scenes = orderScenes(data)
    validateClues(data)
    return { scenes, catalog: indexScenes(data) }
  } catch (error) {
    return { error: explain(error) }
  }
}

const views = [
  ['cards', '看板', 'grid'], ['list', '列表', 'menu'], ['clues', '线索', 'graph'],
] as const

export function SceneBoard({ data, onCommit, onProtectedChange, onJump, onChapter, renderAssociations,initialNodeId,initialClueId }: SceneBoardProps) {
  const [view, setView] = useState<SceneView>(initialClueId?'clues':'cards')
  const [selected, select] = useState(initialNodeId??'')
  const [query, setQuery] = useState('')
  const [status, setStatus] = useState('')
  const [draft, setDraft] = useState<Draft>()
  const [sending, setSending] = useState<Submission>()
  const [error, setError] = useState('')
  const inFlight = useRef(false)
  const composing = useRef(false)
  const guarded = !!(draft || sending)
  const board = draft?.base ?? sending?.base ?? data
  const otherWork = !sameScope(board, data)
  const denied = !onCommit || !!data.structureOnly
  const stale = !!draft && !sending && (denied || board.snapshot !== data.snapshot)
  const projection = useMemo(() => prepare(board), [board])
  const locked = !!sending || stale
  // Hold the old selection while a draft pins its source. Reset only when the visible scope changes.
  const scope = JSON.stringify([board.projectId, board.workId, board.templateId])

  useLayoutEffect(() => { onProtectedChange?.(guarded) }, [guarded, onProtectedChange])
  useLayoutEffect(() => {
    setQuery('')
    setStatus('')
    select(initialNodeId??'')
    setError('')
    setView(initialClueId?'clues':'cards')
    composing.current = false
  }, [scope])
  // Confirmation and a new authoritative view may arrive in either order.
  useLayoutEffect(() => {
    if (sending?.acknowledged && (otherWork || sending.base.snapshot !== data.snapshot)) {
      setSending(undefined)
      setDraft(undefined)
      inFlight.current = false
    }
  }, [sending, data.snapshot, otherWork])

  if (otherWork) return <p className="sc-message" role="alert">原作品还有未处理的场景更改，请先返回原作品。</p>
  if (!projection.scenes) return <p className="sc-message" role="alert">{projection.error}</p>

  const { scenes, catalog } = projection
  const mode = board.structureOnly && view === 'clues' ? 'cards' : view
  const state = board.statuses.some(s => s.id === status) ? status : ''
  const visible = mode === 'clues' ? scenes : catalog.filter(scenes, query, state)
  const node = visible.find(n => n.id === (draft?.nodeId ?? selected)) ?? visible[0]
  const filtered = mode !== 'clues' && !!(query.trim() || state)
  const canMove = !!onCommit && !filtered && !guarded && mode !== 'clues'
  const canEdit = !!onCommit && !board.structureOnly && !locked
  const remaining = board.clues.filter(c => c.targetId === null).length

  function choose(id: string) {
    if (composing.current || locked || node?.id === id) return
    if (draft) {
      setError('请先保存或放弃当前修改，再切换场景。')
      return
    }
    select(id)
    setError('')
  }

  function discard() {
    if (sending || composing.current) return
    setDraft(undefined)
    setError('')
  }

  async function submit(build: () => SceneCommand | null) {
    if (!onCommit || locked || composing.current || inFlight.current) return
    try {
      const command = build()
      if (!command) return
      if (!sameScope(command, data) || command.snapshot !== data.snapshot) throw new Error('场序已变化。')
      inFlight.current = true
      setSending({ base: board, acknowledged: false })
      setError('')
      if (command.kind === 'move') select(command.nodeId)
      await onCommit(command)
      setSending({ base: board, acknowledged: true })
    } catch (cause) {
      inFlight.current = false
      setSending(undefined)
      setError(explain(cause))
    }
  }

  function changeFields(fields: SceneFields) {
    if (!canEdit || !node) return
    setError('')
    setDraft(JSON.stringify(fields) === JSON.stringify(sceneFields(node)) ? undefined :
      { base: board, nodeId: node.id, kind: 'fields', fields })
  }

  const links = board.chapterLinks?.filter(link => link.nodeId === node?.id) ?? []
  const clues = mode === 'clues'
  return <section className="sc-board" aria-label="场序编排"
    onCompositionStartCapture={() => { composing.current = true }}
    onCompositionEndCapture={() => { composing.current = false }}
    onKeyDown={e => {
      if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229 || composing.current) e.stopPropagation()
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') { e.stopPropagation(); e.preventDefault() }
    }}>
    <div className="sc-toolbar">
      <strong><Icon name="film"/>场序</strong>
      <div role="group" aria-label="编排视图" className="sc-modes">
        {views.map(([key, title, icon]) => key === 'clues' && board.structureOnly ? null :
          <button key={key} type="button" aria-pressed={mode === key} aria-label={title}
            disabled={locked || (!!draft && (clues || key === 'clues'))}
            onClick={() => {
              if (composing.current) return
              if (node) select(node.id)
              if (key === 'clues') { setQuery(''); setStatus('') }
              setView(key)
              setError('')
            }}>
            <Icon name={icon} size={14}/>{title}
            {key === 'clues' && remaining > 0 && <span title="未回收">{remaining}</span>}
          </button>)}
      </div>
      <div className="sc-filters">
        {!clues && <>
          <label className="sc-search">
            <Icon name="search" size={15}/>
            <input type="search" placeholder={board.structureOnly ? '搜索标题、摘要、章节' : '搜索场景、人物、地点…'}
              aria-label="搜索场景" value={query} disabled={guarded}
              onChange={e => setQuery(e.currentTarget.value)}
              onKeyDown={e => {
                if (e.key === 'Escape' && !e.nativeEvent.isComposing && !composing.current) {
                  e.preventDefault()
                  e.stopPropagation()
                  setQuery('')
                }
              }}/>
          </label>
          {!board.structureOnly && <select value={state} disabled={guarded} aria-label="筛选状态"
            onChange={e => setStatus(e.currentTarget.value)}>
            <option value="">全部状态</option>
            {board.statuses.map(s => <option value={s.id} key={s.id}>{s.name}</option>)}
          </select>}
        </>}
        <small>{filtered ? visible.length + ' / ' : ''}{scenes.length} 场</small>
      </div>
    </div>

    {stale ? <div className="sc-alert" role="alert">
      <span>{denied ? '当前场景已变为只读。' : '原场景已有更新。'}请先复制草稿，再重新载入。</span>
      <textarea aria-label="保留的草稿" readOnly value={draft && recoveryText(draft)} rows={2} onFocus={e => e.target.select()}/>
      <button type="button" onClick={discard}>放弃草稿并刷新</button>
    </div> : error && <div role="alert" className="sc-alert">
      <Icon name="warning" size={15}/><span>{error}</span>
      <button type="button" aria-label="关闭提示" onClick={() => setError('')}><Icon name="close"/></button>
    </div>}

    <div className="sc-body" data-mode={mode} data-empty={!node}>
      <SceneCards board={board} scenes={scenes} visible={visible} selectedId={node?.id ?? ''}
        disabled={locked} canMove={canMove} onSelect={choose} view={clues ? 'list' : mode}
        onMove={(id, target, side) => {
          if (canMove) void submit(() => moveScene(board, id, target, side))
        }}/>
      {node && (clues ? <CluePanel board={board} scenes={scenes} node={node} initialClueId={initialClueId}
        text={draft?.kind === 'clue' ? draft.text : ''} onSelect={choose}
        onTextChange={text => {
          setError('')
          setDraft(text ? { kind: 'clue', text, base: board, nodeId: node.id } : undefined)
        }} onSubmit={command => void submit(() => command)} disabled={!canEdit}/>
      : <div className="sc-side">
        {board.structureOnly ? <div className="sc-read">
          <strong>{node.title}</strong><p>{node.summary || '暂无摘要'}</p>
        </div> : <SceneInspector node={node} board={board} dirty={!!draft} disabled={!canEdit}
          draft={draft?.kind === 'fields' ? draft.fields : sceneFields(node)}
          onJump={guarded ? undefined : onJump} onChange={changeFields} onDiscard={discard}
          onSave={() => {
            if (draft?.kind === 'fields') void submit(() => editScene(board, node.id, draft.fields))
          }}/>}
        {renderAssociations?.(node.id,guarded||denied)}
        {(links.length > 0 || board.structureOnly) && <div className="sc-chapters">
          <strong>关联章节</strong>
          {links.length === 0 && <small>尚未关联正文</small>}
          {links.map(link => <button key={link.id} type="button" disabled={guarded || !onChapter || link.chapterArchived}
            onClick={() => onChapter?.(link)}><Icon name="file" size={14}/>
            <span>{link.chapterTitle}</span>{link.chapterArchived && <small>已归档</small>}
          </button>)}
        </div>}
      </div>)}
    </div>
    <div className="sc-foot" role="status">
      {!onCommit ? '只读' : sending ? sending.acknowledged ? '已提交，等待读取新版本…' : '正在提交…' :
        draft ? '当前输入尚未保存' : filtered ? '清除筛选后可调整场序' :
          clues ? '选择左侧场景记录线索' : scenes.length > 1 ? '拖动卡片或按 Alt + ↑ / ↓ 调整同级场序' : ''}
    </div>
  </section>
}
