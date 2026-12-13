import { useEffect, useMemo, useState } from 'react'
import { Dialog } from '../UI'
import { Icon } from '../Icons'
import { explain } from '../native'
import type { Writer } from '../useWriter'
import { readWindowLayout,writeWindowLayout } from './layout'
import { roles,windowsApi,type Role,type Spec,type Target } from './api'
import './workspace.css'

export function WorkspacePanel({projectId,target,light,writer,onClose}:{
  projectId:string;target:Target;light:boolean;writer:Writer;onClose:()=>void
}) {
  const [slots,setSlots] = useState<Spec[]>([])
  const [saved,setSaved] = useState<Spec[]>([])
  const [ready,setReady] = useState(false)
  const [layoutError,layoutProblem] = useState('')
  const [error,problem] = useState('')
  const [message,notice] = useState('')
  const known=useMemo(()=>writer.project?.works.flatMap(work=>work.chapters.map(chapter=>({
    workId:work.id,documentId:work.documentId,chapterId:chapter.id,
  }))) ?? [],[writer.project?.works])
  useEffect(()=>{
    let live = true
    layoutProblem('')
    try { setSaved(readWindowLayout(projectId,undefined,known)) }
    catch (error) { layoutProblem(explain(error)) }
    void windowsApi.list(projectId).then(value=>{if (live) {setSlots(value);setReady(true)}},
      error=>{if (live) problem(explain(error))})
    return ()=>{live=false}
  },[projectId,known])

  async function open(next:Spec[],replace:boolean) {
    if (!ready || writer.busy) return
    problem('')
    notice('')
    const opened = await writer.openAuxiliary(async()=> {
      if (replace) {
        const plan = next.filter(slot => writer.project?.works.some(work => work.id===slot.target.workId && work.documentId===slot.target.documentId &&
          work.chapters.some(chapter=>chapter.id===slot.target.chapterId && !chapter.archived)))
        if (plan.length!==next.length) throw new Error('布局引用的作品或章节已归档或移除。请选择当前章节新建窗口。')
      }
      await windowsApi.open(projectId,next,replace,light)
    })
    if (opened) onClose()
  }
  async function save() {
    if (!ready || layoutError || writer.busy) return
    problem('')
    try {
      const current = await windowsApi.list(projectId)
      if (!current.length) {setSlots(current);problem('请先打开一个辅助窗口。');return}
      writeWindowLayout(projectId,current,undefined,known)
      setSlots(current)
      setSaved(current)
      notice('辅助窗口布局已保存。')
    } catch(error) { problem(explain(error)) }
  }
  async function reveal() {
    problem('')
    try {
      await windowsApi.reveal(projectId)
      notice('辅助窗口已移回可见屏幕。')
    } catch(error) { problem(explain(error)) }
  }
  return <Dialog title="辅助窗口" busy={!!writer.busy} error={error || writer.error || layoutError} close={onClose}>
    <div className="workspace-actions">
      {(['reference','navigator'] as Role[]).map(role=><button key={role}
        disabled={!ready || !!writer.busy || slots.length>=3} onClick={()=>void open([{role,target}],false)}>
        <Icon name={role==='reference'?'book':'layers'} size={16}/>{roles[role]}
      </button>)}
    </div>
    <p className="form-hint">辅助窗口显示已保存的内容，可独立选章并定位主窗口。</p>
    <div className="workspace-layout">
      <span>当前打开 {slots.length} 个窗口</span>
      <button disabled={!ready || !!writer.busy} onClick={()=>void windowsApi.list(projectId).then(setSlots,error=>problem(explain(error)))}>刷新</button>
      <button disabled={!slots.length || !!writer.busy} onClick={()=>void reveal()}>将窗口移回屏幕</button>
      <button disabled={!ready || !!writer.busy || !!layoutError} onClick={()=>void save()}>记住当前布局</button>
      <button disabled={!saved.length || !!writer.busy || !!layoutError} onClick={()=>void open(saved,true)}>恢复已记住的布局</button>
    </div>
    {message && <p role="status" className="form-hint">{message}</p>}
    <div className="actions"><button data-initial disabled={!!writer.busy} onClick={onClose}>关闭</button></div>
  </Dialog>
}
