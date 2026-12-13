import { useEffect, useRef, useState } from 'react'
import { explain } from '../native'
import { checkReceipt } from './commands'
import { CharacterWorkspace } from './CharacterWorkspace'
import { directory, locate } from './directory'
import { hasSource, type ContextTarget } from './context'
import { castNative, loadPersonalContext } from './native'
import type { CharacterCommand, CharacterData, CharacterLocation } from './types'

interface Props {
  projectId: string
  documentId?: string
  initialCharacterId?: string
  onContextTarget?:(target:ContextTarget)=>void
  onInspectLore?: (entityId: string) => void
  onProtectedChange: (protectedDraft: boolean) => void
}

export function CharacterPanel({ projectId, documentId, initialCharacterId, onInspectLore, onContextTarget, onProtectedChange }: Props) {
  const [retry, setRetry] = useState(0)
  const [data, setData] = useState<CharacterData>()
  const [failure, setFailure] = useState('')
  const current = useRef(false)
  useEffect(() => {
    let active = true
    current.current = true
    castNative.load(projectId).then(next => {
      if (next.projectId !== projectId) throw new Error('人物资料不属于当前项目。')
      directory(next)
      if (active) setData(next)
    }).catch(reason => { if (active) setFailure(explain(reason)) })
    return () => { active = false; current.current = false }
  }, [projectId, retry])

  async function commit(request: CharacterCommand) {
    if (!data || !documentId || request.projectId !== projectId) throw new Error('COMMAND_PERMISSION_DENIED')
    try {
      const { data: next, receipt } = await castNative.commit(documentId, request)
      if (next.projectId !== projectId) throw new Error('MIGRATION_COMMIT_UNKNOWN')
      checkReceipt(directory(data), request, receipt)
      directory(next)
      setData(next)
      return receipt
    } catch (reason) {
      // The editor keeps the old form buffer when published data changes.
      if ((reason instanceof Error ? reason.message : reason) === 'REVISION_CONFLICT') setRetry(attempt => attempt + 1)
      throw reason
    }
  }

  async function inspect(location: CharacterLocation) {
    if (!onInspectLore || location.projectId !== projectId || location.type !== 'lore') return
    try {
      const next = await castNative.load(projectId)
      const confirmed = locate(directory(next), location.characterId, location.referenceId)
      if (confirmed.projectId !== projectId || confirmed.type !== location.type ||
          confirmed.targetId !== location.targetId || confirmed.workId !== location.workId)
        throw new Error('原引用已经变化，请重新核对。')
      if (current.current) onInspectLore(confirmed.targetId)
    } catch (reason) {
      if (current.current) setFailure(explain(reason))
    }
  }

  async function inspectContext(target:ContextTarget) {
    try {
      const fresh=await loadPersonalContext(projectId,target.personId)
      if(fresh.projectId!==projectId||!hasSource(fresh,target))throw Error('人物来源已变化，请重新核对。')
      if(current.current)onContextTarget?.(target)
    } catch(reason){if(current.current)setFailure(explain(reason))}
  }

  if (data) return <>
    {!documentId && <p className="cast-session-note">新建作品并打开正文后可以编辑人物档案。</p>}
    {failure && <p className="cast-error" role="alert">{failure}</p>}
    <CharacterWorkspace data={data} loadContext={loadPersonalContext} onContextTarget={onContextTarget?inspectContext:undefined} initialCharacterId={initialCharacterId}
      onInspect={onInspectLore ? location => void inspect(location) : undefined}
      onCommit={documentId ? commit : undefined}
      onProtectedChange={onProtectedChange}/>
  </>
  return <div className="cast-load">
    <h1>人物档案</h1>
    {failure ? <><p role="alert">{failure}</p>
      <button type="button" onClick={() => { setFailure(''); setRetry(attempt => attempt + 1) }}>重新读取</button></>
      : <p role="status">正在读取人物资料…</p>}
  </div>
}
