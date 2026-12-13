import { useEffect, useState } from 'react'
import { explain } from '../native'
import { checkReceipt } from './commands'
import { CharacterWorkspace } from './CharacterWorkspace'
import { directory } from './directory'
import { castNative } from './native'
import type { CharacterCommand, CharacterData } from './types'

interface Props {
  projectId: string
  documentId?: string
  onProtectedChange: (protectedDraft: boolean) => void
}

export function CharacterPanel({ projectId, documentId, onProtectedChange }: Props) {
  const [retry, setRetry] = useState(0)
  const [data, setData] = useState<CharacterData>()
  const [failure, setFailure] = useState('')
  useEffect(() => {
    let active = true
    castNative.load(projectId).then(next => {
      if (next.projectId !== projectId) throw new Error('人物资料不属于当前项目。')
      directory(next)
      if (active) setData(next)
    }).catch(reason => { if (active) setFailure(explain(reason)) })
    return () => { active = false }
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

  if (data) return <>
    {!documentId && <p className="cast-session-note">新建作品并打开正文后可以编辑人物档案。</p>}
    <CharacterWorkspace data={data} onCommit={documentId ? commit : undefined}
      onProtectedChange={onProtectedChange}/>
  </>
  return <div className="cast-load">
    <h1>人物档案</h1>
    {failure ? <><p role="alert">{failure}</p>
      <button type="button" onClick={() => { setFailure(''); setRetry(attempt => attempt + 1) }}>重新读取</button></>
      : <p role="status">正在读取人物资料…</p>}
  </div>
}
