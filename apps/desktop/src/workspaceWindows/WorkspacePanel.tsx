import { useEffect, useMemo, useRef, useState } from 'react'
import { Dialog } from '../UI'
import { Icon } from '../Icons'
import { explain } from '../native'
import type { Writer } from '../useWriter'
import { windowSnapshot,saveWindowLayout,type WindowSnapshot } from './layout'
import { roles,windowsApi,type Role,type Spec,type Target } from './api'
import './workspace.css'

export function WorkspacePanel({projectId,target,light,writer,onClose}:{
  projectId:string;target:Target;light:boolean;writer:Writer;onClose:()=>void
}) {
  const [slots,setSlots] = useState<Spec[]>([])
  const [saved,setSaved] = useState<WindowSnapshot>()
  const [ready,setReady] = useState(false)
  const [pending,setPending] = useState(true)
  const request=useRef(0)
  const busy=!!writer.busy || pending
  const [layoutError,layoutProblem] = useState('')
  const [error,problem] = useState('')
  const [message,notice] = useState('')
  const known=useMemo(()=>writer.project?.works.flatMap(work=>work.chapters.map(chapter=>({
    workId:work.id,documentId:work.documentId,chapterId:chapter.id,
  }))) ?? [],[writer.project?.works])
  useEffect(()=>{
    const token=++request.current
    layoutProblem('')
    setPending(true)
    setReady(false)
    setSaved(undefined)
    problem('')
    notice('')
    try { setSaved(windowSnapshot(projectId,undefined,known)) }
    catch (error) { layoutProblem(explain(error)) }
    void windowsApi.list(projectId).then(value=>{
      if (request.current===token) {setSlots(value);setReady(true)}
    },error=>{if (request.current===token) problem(explain(error))})
      .finally(()=>{if (request.current===token) setPending(false)})
    return ()=>{++request.current}
  },[projectId,known])

  async function open(next:Spec[],replace:boolean) {
    if (!ready || busy) return
    problem('')
    notice('')
    const opened = await writer.openAuxiliary(async()=> {
      if (replace) {
        if (!saved || windowSnapshot(projectId,undefined,known).raw!==saved.raw) {
          throw new Error('辅助窗口布局已改变，请刷新后再恢复。')
        }
        const plan = next.filter(slot => writer.project?.works.some(work => work.id===slot.target.workId && work.documentId===slot.target.documentId &&
          work.chapters.some(chapter=>chapter.id===slot.target.chapterId && !chapter.archived)))
        if (plan.length!==next.length) throw new Error('布局引用的作品或章节已归档或移除。请选择当前章节新建窗口。')
      }
      await windowsApi.open(projectId,next,replace,light)
    })
    if (opened) onClose()
  }
  async function inspect(action:'refresh'|'reveal'|'save') {
    if (busy || (action==='save' && (!ready || layoutError))) return
    const token=++request.current
    setPending(true)
    problem('')
    notice('')
    try {
      if (action==='reveal') await windowsApi.reveal(projectId)
      if (request.current!==token) return
      const current=await windowsApi.list(projectId)
      if (request.current!==token) return
      setSlots(current)
      setReady(true)
      if (action==='refresh') {
        try { setSaved(windowSnapshot(projectId,undefined,known));layoutProblem('') }
        catch (error) { setSaved(undefined);layoutProblem(explain(error)) }
        return
      }
      if (!current.length) {problem('请先打开一个辅助窗口。');return}
      if (action==='reveal') {
        notice('辅助窗口已移回可见屏幕。')
        return
      }
      if (!saved || saved.project!==projectId) throw new Error('辅助窗口布局需要重新核对。')
      const result=await saveWindowLayout(saved,current,undefined,()=>request.current===token)
      if (request.current!==token) return
      setSaved(result)
      notice('辅助窗口布局已保存。')
    } catch(error) {
      if (request.current===token) {setReady(false);problem(explain(error))}
    } finally {
      if (request.current===token) setPending(false)
    }
  }
  return <Dialog title="辅助窗口" busy={busy} error={error || writer.error || layoutError} close={onClose}>
    <div className="workspace-actions">
      {(['reference','navigator'] as Role[]).map(role=><button key={role}
        disabled={!ready || busy || slots.length>=3} onClick={()=>void open([{role,target}],false)}>
        <Icon name={role==='reference'?'book':'layers'} size={16}/>{roles[role]}
      </button>)}
    </div>
    <p className="form-hint">辅助窗口显示已保存的内容，可独立选章并定位主窗口。</p>
    <div className="workspace-layout">
      <span>{pending?'正在核对窗口…':ready?'当前打开 '+slots.length+' 个窗口':'窗口位置待核对'}</span>
      <button disabled={busy} onClick={()=>void inspect('refresh')}>刷新</button>
      <button disabled={(ready && !slots.length) || busy} onClick={()=>void inspect('reveal')}>将窗口移回屏幕</button>
      <button disabled={!ready || busy || !!layoutError} onClick={()=>void inspect('save')}>记住当前布局</button>
      <button disabled={!ready || !saved?.slots.length || busy || !!layoutError} onClick={()=>saved && void open(saved.slots,true)}>恢复已记住的布局</button>
    </div>
    {message && <p role="status" className="form-hint">{message}</p>}
    <div className="actions"><button data-initial disabled={busy} onClick={onClose}>关闭</button></div>
  </Dialog>
}
