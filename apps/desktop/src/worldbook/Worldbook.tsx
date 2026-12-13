import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { explain } from '../native'
import { validateLore, worldNames } from './catalog'
import { Library } from './Library'
import { validateLinks } from './links'
import { decideProposal, findPublished, validateReview } from './review'
import { TraceDesk, type TraceLocation } from './TraceDesk'
import { ReviewDesk } from './ReviewDesk'
import { resolveRules } from './rules'
import { RulePanel } from './RulePanel'
import type { UsageTarget, WorldbookCommand, WorldbookData } from './types'
import { validateWorlds } from './worlds'
import { WorldPanel } from './WorldPanel'
import './worldbook.css'

export interface WorldbookProps {
  data: WorldbookData
  initialEntityId?: string
  initialEventTraceId?: string
  documentId?: string
  refreshDirectory?: () => Promise<WorldbookData>
  initialWorldId?:string
  initialRuleId?:string
  /** Resolve on durable acceptance and publish a new immutable data snapshot. */
  onCommit?: (change: WorldbookCommand) => Promise<void | { createdId: string }>
  /** When true, the host must block close, project switches and pane replacement. */
  onProtectedChange?: (protectedInput: boolean) => void
  onJump?: (target: UsageTarget, stillSelected?: () => boolean) => void
  canJump?: (target: UsageTarget) => boolean
}

export function validateWorldbook(data: WorldbookData) {
  validateWorlds(data)
  validateLinks(data)
  validateReview(data)
  const names = worldNames(data)
  for (const entity of data.entities) validateLore(data, entity, names)
  for (const { fields } of data.proposals) validateLore(data, fields, names)
  for (const { fields } of data.history) validateLore(data, fields, names)
  resolveRules(data, null, null)
}

const sections = [
  ['library', '设定库', 'book'], ['worlds', '世界档案', 'world'],
  ['rules', '运行规则', 'layers'], ['review', '提案中心', 'outline'], ['trace', '版本与来源', 'history'],
] as const
type Section = typeof sections[number][0]
type Pending = { source: WorldbookData, command: WorldbookCommand, accepted: boolean, createdId?: string }

export function Worldbook({ data, initialEntityId, initialWorldId, initialRuleId, initialEventTraceId, documentId, refreshDirectory, onCommit, onProtectedChange, onJump, canJump }: WorldbookProps) {
  const [section, setSection] = useState<Section>(initialEventTraceId?'trace':initialWorldId?'worlds':initialRuleId?'rules':'library')
  // TraceDesk chooses its first target at mount. Seed it before rendering
  // the trace tab, including the return trip from an event's own editor.
  const [traceStart,setTraceStart]=useState<TraceLocation|undefined>(
    initialEventTraceId ? {kind:'event',id:initialEventTraceId} : undefined)
  const [draft, pin] = useState<WorldbookData>()
  const [sending, setSending] = useState<Pending>()
  const [generation, reset] = useState(0)
  const [focus, setFocus] = useState<{ proposal?: string, entity?: string, world?: string, rule?: string, links?: boolean }>({ entity: initialEntityId,world:initialWorldId,rule:initialRuleId })
  const [error, setError] = useState('')
  const [ime, setIme] = useState(false)
  const active = useRef(false)
  const base = draft ?? sending?.source ?? data
  const different = base.projectId !== data.projectId
  const protectedInput = !!draft || !!sending || ime
  const stale = !!draft && !sending && (!onCommit || data.snapshot !== base.snapshot)
  const invalid = useMemo(() => {
    try {
      validateWorldbook(base)
      return ''
    } catch (cause) {
      return explain(cause)
    }
  }, [base])

  useLayoutEffect(() => { onProtectedChange?.(protectedInput) }, [protectedInput, onProtectedChange])
  useLayoutEffect(() => {
    setSection(initialEventTraceId ? 'trace' : initialWorldId?'worlds':initialRuleId?'rules':'library')
    setTraceStart(initialEventTraceId ? {kind:'event',id:initialEventTraceId} : undefined)
    setFocus({ entity: initialEntityId,world:initialWorldId,rule:initialRuleId })
    setError('')
    setIme(false)
  }, [base.projectId, initialEntityId, initialWorldId, initialRuleId, initialEventTraceId])
  useLayoutEffect(() => {
    if (!sending?.accepted || (!different && sending.source.snapshot === data.snapshot)) return
    // The host may publish before or after the native acknowledgment. Never move
    // proposed content into the canonical library on the strength of a click.
    if (!different) {
      const { source, command, createdId } = sending
      if (command.kind === 'propose') {
        const proposal = findPublished(source.proposals, data.proposals, createdId)
        setFocus({ proposal })
        if (proposal) setSection('review')
        else setError('已提交，请在提案中心核对新记录。')
      } else if (command.kind === 'confirm') {
        const entity = command.entityId ?? findPublished(source.entities, data.entities, createdId)
        setFocus({ entity })
        if (entity) setSection('library')
      } else if (command.kind === 'saveRule') {
        setFocus({ rule: command.ruleId ?? findPublished(source.rules, data.rules, createdId) })
      } else if (command.kind === 'saveWorld') {
        setFocus({ world: command.worldId ?? findPublished(source.worlds, data.worlds, createdId) })
      } else if (command.kind === 'relate' || command.kind === 'use') {
        setFocus({ entity: command.entityId, links: true })
      } else {
        setFocus({ proposal: command.kind === 'requestReview' ? command.proposalId : undefined })
      }
    }
    active.current = false
    setSending(undefined)
    pin(undefined)
  }, [sending, different, data])

  function dirty(next: boolean) {
    if (active.current) return
    setError('')
    pin(next ? base : undefined)
  }

  async function submit(command: WorldbookCommand) {
    if (!onCommit || different || ime || stale || active.current || invalid) return
    if (command.projectId !== data.projectId || command.snapshot !== data.snapshot) {
      setError('当前项目已更新，请核对后再提交。')
      return
    }
    active.current = true
    const request = { source: base, command, accepted: false }
    setSending(request)
    setError('')
    try {
      const receipt = await onCommit(command)
      setSending({ ...request, accepted: true, createdId: receipt?.createdId })
    } catch (cause) {
      active.current = false
      setSending(undefined)
      setError(explain(cause))
    }
  }

  if (invalid) return <p className="wb-notice" role="alert">{invalid}</p>
  const locked = !!sending || different
  const readOnly = !onCommit || stale
  const common = { data: base, disabled: locked, readOnly, onDirtyChange: dirty, onSubmit: submit }
  const inspect = (kind:TraceLocation['kind']) => documentId ? (id:string,versionId?:string) => {
    if (protectedInput) return
    setTraceStart({kind,id,versionId})
    setSection('trace')
  } : undefined
  const waiting = base.proposals.filter(p => p.stage === 'pending').length

  return <>
    {different && <p className="wb-notice" role="alert">原项目还有未处理内容，请先返回原项目。</p>}
    <section className="wb-book" aria-label="世界观与设定集" hidden={different}
      onCompositionStartCapture={() => setIme(true)} onCompositionEndCapture={() => setIme(false)}
      onBlurCapture={() => setIme(false)}
      onKeyDown={e => {
        if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229 || ime) e.stopPropagation()
        if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
          e.preventDefault()
          e.stopPropagation()
        }
      }}>
      <nav className="wb-tabs" aria-label="世界观视图">
        {sections.filter(([key]) => key !== 'trace' || documentId).map(([key, title, icon]) =>
          <button type="button" key={key} aria-label={title} aria-pressed={section === key}
            disabled={protectedInput} onClick={() => { setSection(key); setError('') }}>
            <Icon name={icon} size={15}/>{title}
            {key === 'review' && base.proposals.length > 0 && <b>{base.proposals.length}</b>}
          </button>)}
      </nav>
      {stale ? <div className="wb-notice" role="alert">
        <span>{onCommit ? '项目已有更新。' : '写入权限已撤销。'}请先复制需要保留的内容。</span>
        <button type="button" onClick={() => { dirty(false); reset(n => n + 1) }}>放弃草稿并刷新</button>
      </div> : error && <div className="wb-notice" role="alert">
        <span>{error}</span><button type="button" aria-label="关闭提示" onClick={() => setError('')}><Icon name="close"/></button>
      </div>}
      <div className="wb-body" key={JSON.stringify([base.projectId, base.snapshot, generation])}>
        {section === 'trace' && documentId && <TraceDesk key={JSON.stringify(traceStart)} initial={traceStart} projectId={base.projectId} documentId={documentId}
          onJump={onJump} canJump={canJump} onOpen={async (kind,id,stillSelected) => {
            const next = refreshDirectory ? await refreshDirectory() : base
            if (!stillSelected()) return
            const sectionFor = { entity:'library', world:'worlds', rule:'rules', proposal:'review' } as const
            if (kind === 'event') return
            const records = { entity:next.entities, world:next.worlds, rule:next.rules, proposal:next.proposals }[kind]
            if (!records.some(row => row.id===id)) throw new Error('目的档案已经变化，请重新核对。')
            setFocus({[kind]:id})
            setSection(sectionFor[kind])
          }}/>}
        {section === 'library' && <Library {...common} onTrace={inspect('entity')} guarded={!!draft || !!sending} onJump={onJump} canJump={canJump}
          initialId={focus.entity} initialLinks={focus.links}/>}
        {section === 'worlds' && <WorldPanel {...common} onTrace={inspect('world')} initialId={focus.world}/>}
        {section === 'rules' && <RulePanel {...common} onTrace={inspect('rule')} initialRuleId={focus.rule}/>}
        {section === 'review' && <ReviewDesk data={base} disabled={locked} onTrace={inspect('proposal')} initialId={focus.proposal}
          onDecide={readOnly ? undefined : (id, action) => {
            try { void submit(decideProposal(base, id, action)) }
            catch (cause) { setError(explain(cause)) }
          }}/>}
      </div>
      <div className="wb-status" role="status">
        <span>{sending ? sending.accepted ? '已提交，等待读取新版本…' : '正在提交…' :
          draft ? '草稿未提交' : !onCommit ? '只读' : '项目共享'}</span>
        <span>{base.entities.length} 条设定　{base.proposals.length - waiting} 份提案　{waiting} 份待确认</span>
      </div>
    </section>
  </>
}
