import { useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { explain } from '../native'
import { Worldbook, validateWorldbook } from './Worldbook'
import type { UsageTarget, WorldbookCommand, WorldbookData } from './types'

interface Receipt {
  projectId: string
  commandId: string
  previousSnapshot: string
  snapshot: string
  recordId: string
}

interface Props {
  projectId: string
  documentId?: string
  initialEntityId?: string
  initialEventTraceId?: string
  initialWorldId?:string
  initialRuleId?:string
  initialData?:WorldbookData
  onProtectedChange: (draft: boolean) => void
  onJump?: (target: UsageTarget) => void
  canJump?: (target: UsageTarget) => boolean
}

function load(projectId: string) {
  return invoke<WorldbookData>('worldbook_directory', { projectId }).then(data => {
    if (data.projectId !== projectId) throw new Error('设定资料不属于当前项目。')
    validateWorldbook(data)
    return data
  })
}

function published(data: WorldbookData, change: WorldbookCommand, id: string) {
  switch (change.kind) {
    case 'saveRule': return (change.ruleId === null || change.ruleId === id) && data.rules.some(rule => rule.id === id)
    case 'saveWorld': return (change.worldId === null || change.worldId === id) && data.worlds.some(world => world.id === id)
    case 'propose': return data.proposals.some(proposal => proposal.id === id)
    case 'requestReview': return change.proposalId === id && data.proposals.some(proposal => proposal.id === id && proposal.stage === 'pending')
    case 'confirm': return (change.entityId === null || change.entityId === id) &&
      !data.proposals.some(proposal => proposal.id === change.proposalId) && data.entities.some(entity => entity.id === id)
    case 'reject': return change.proposalId === id && !data.proposals.some(proposal => proposal.id === id)
    case 'relate': return data.relations.some(relation => relation.id === id && relation.sourceEntityId === change.entityId)
    case 'use': return data.usages.some(link => link.id === id && link.loreEntityId === change.entityId &&
      link.targetType === change.targetType && link.targetId === change.targetId)
  }
}

export function WorldbookPanel({ projectId, documentId, initialEntityId,initialEventTraceId,initialWorldId,initialRuleId,initialData,onProtectedChange, onJump, canJump }: Props) {
  const [version, refresh] = useState(0)
  const [data, setData] = useState<WorldbookData|undefined>(initialData)
  const [failure, setFailure] = useState('')
  const seeded=useRef(!!initialData)
  const current = useRef<symbol | null>(null)
  const pending = useRef<{ fingerprint: string; key: string } | undefined>(undefined)
  useEffect(() => {
    if(seeded.current){
      seeded.current=false
      current.current=Symbol(projectId)
      return()=>{current.current=null}
    }
    let active = true
    current.current = Symbol(projectId)
    load(projectId).then(next => { if (active) setData(next) }).catch(error => {
      if (active) setFailure(explain(error))
    })
    return () => { active = false; current.current = null }
  }, [projectId, version])

  async function commit(change: WorldbookCommand) {
    if (!data || !documentId || projectId !== change.projectId || data.snapshot !== change.snapshot)
      throw new Error('REVISION_CONFLICT')
    const { projectId: commandProjectId, snapshot, ...edit } = change
    const fingerprint = JSON.stringify([documentId, change])
    if (pending.current?.fingerprint !== fingerprint)
      pending.current = { fingerprint, key: crypto.randomUUID() }
    const commandId = pending.current.key
    try {
      const result = await invoke<{ receipt: Receipt; data: WorldbookData }>('worldbook_commit', {
        documentId, request: { projectId: commandProjectId, snapshot, commandId, edit },
      })
      const { receipt, data: next } = result
      if (receipt.projectId !== projectId || next.projectId !== projectId ||
          receipt.commandId !== commandId || receipt.previousSnapshot !== snapshot ||
          receipt.snapshot === snapshot) throw new Error('MIGRATION_COMMIT_UNKNOWN')
      validateWorldbook(next)
      if (next.snapshot !== receipt.snapshot || !published(next, change, receipt.recordId)) {
        setData(next)
        throw new Error('无法核对已提交的设定，请保留当前输入并重新读取。')
      }
      pending.current = undefined
      setData(next)
      return { createdId: receipt.recordId }
    } catch (cause) {
      const reason = cause instanceof Error ? cause.message : cause
      if (reason === 'REVISION_CONFLICT') {
        pending.current = undefined
        refresh(attempt => attempt + 1)
        throw new Error('项目设定已更新，请保留当前输入并核对新版本。')
      }
      if (reason === 'COMMAND_INVALID')
        throw new Error('本次操作的字段或作用域不符合要求，请核对后重试。')
      if (reason === 'MIGRATION_COMMIT_UNKNOWN')
        throw new Error('保存结果尚未确认。保持当前内容重试可避免重复提交。')
      throw cause
    }
  }

  async function locate(target: UsageTarget, stillSelected = () => true) {
    const scope = current.current
    if (!onJump || target.archived || target.projectId !== projectId) return
    try {
      const next = await load(projectId)
      const confirmed = next.targets.find(row => row.id === target.id && row.type === target.type &&
        row.workId === target.workId && row.worldId === target.worldId && !row.archived)
      if (!scope || scope !== current.current || !stillSelected()) return
      if (!confirmed) {
        setData(next)
        setFailure('引用目的地已变化，请查看当前项目记录。')
        return
      }
      onJump(confirmed)
    } catch (error) {
      if (scope && scope === current.current && stillSelected()) setFailure(explain(error))
    }
  }

  if (!data) return <section className="cast-load" aria-label="世界观与设定集">
    <h1>世界观与设定集</h1>
    {failure ? <><p role="alert">{failure}</p>
      <button type="button" onClick={() => { setFailure(''); refresh(attempt => attempt + 1) }}>重新读取</button></>
      : <p role="status">正在读取世界观与设定…</p>}
  </section>
  return <>
    {!documentId && <p className="cast-session-note">新建作品并打开正文后可以编辑世界观资料。</p>}
    {failure && <p role="alert" className="wb-notice">{failure}</p>}
    <Worldbook data={data} initialEntityId={initialEntityId} initialEventTraceId={initialEventTraceId} initialWorldId={initialWorldId} initialRuleId={initialRuleId} documentId={documentId}
      refreshDirectory={async () => {
        const scope = current.current
        const next = await load(projectId)
        if (!scope || scope !== current.current) throw new Error('项目已切换。')
        setData(next)
        return next
      }}
      onCommit={documentId ? commit : undefined} onProtectedChange={onProtectedChange}
      onJump={onJump ? (target,stillSelected) => void locate(target,stillSelected) : undefined} canJump={canJump}/>
  </>
}
