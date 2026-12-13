import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { explain } from '../native'
import { structures, type StructureView } from './structureApi'
import { arrange } from './tree'

export function StructureHistory({ projectId, view, close }: {projectId:string; view:StructureView; close:()=>void}) {
  const dialog = useRef<HTMLDialogElement>(null)
  const id = useId()
  const [selected, setSelected] = useState(view.history[0]?.id ?? '')
  const [attempt, setAttempt] = useState(0)
  const [snapshot, setSnapshot] = useState<StructureView>()
  const [error, setError] = useState('')
  useLayoutEffect(() => {
    const el = dialog.current!
    el.showModal()
    return () => el.close()
  }, [])
  useEffect(() => {
    let current = true
    setSnapshot(undefined)
    setError('')
    if (selected) void structures.history(projectId,view.workId,view.documentId,selected).then(
      value => { if (current) setSnapshot(value) },
      cause => { if (current) setError(explain(cause)) },
    )
    return () => { current = false }
  }, [projectId,view.workId,view.documentId,selected,attempt])
  return <dialog ref={dialog} className="structure-form" aria-labelledby={id}
    onCancel={e => { e.preventDefault(); close() }}>
    <h3 id={id}>结构历史</h3>
    <div className="structure-fields">{view.history.length ? <label>只读快照
      <select value={selected} onChange={e => setSelected(e.target.value)}>
        {view.history.map(h => <option key={h.id} value={h.id}>r{h.revision} · {h.name} · {new Date(h.createdAt).toLocaleString()}</option>)}
      </select></label> : <p>尚无结构变更记录。</p>}
      {error && <p role="alert">{error} <button type="button" onClick={() => setAttempt(n => n+1)}>重试</button></p>}
      {selected && !snapshot && !error && <p role="status">正在读取快照…</p>}
      {snapshot && <>
        <p>{snapshot.nodes.length} 个节点 · {snapshot.links.length} 条正文关联</p>
        {arrange(snapshot.nodes).rows.map(({node,depth}) => <details className="structure-history-node" key={node.id}
          style={{marginInlineStart:Math.min(depth,6)*9}}>
          <summary>{node.title}{node.archived ? '（已归档）' : ''}</summary>
          <dl><dt>摘要</dt><dd>{node.summary || '—'}</dd><dt>备注</dt><dd>{node.notes || '—'}</dd>
            {Object.entries(node.attributes).map(([k,v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}
          </dl>
          {snapshot.links.filter(link => link.nodeId === node.id).map(link => <p key={link.id}>关联正文 · {link.chapterTitle}</p>)}
        </details>)}
      </>}
    </div><div className="structure-actions"><button type="button" onClick={close}>关闭历史</button></div>
  </dialog>
}
