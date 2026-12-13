import { Component, lazy, Suspense, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import type { Project, Work } from './native'
import './storyWorkspace.css'

const Events = lazy(() => import('./events/EventWorkspace').then(m => ({default: m.EventWorkspace})))
export const storyTools = { events: '故事事件与因果网络' }
export type StoryTool = keyof typeof storyTools

interface Props {
  tool: StoryTool
  project: Project
  work: Work
  onClose: () => void
  notice: string
}

// Keep the writer and its active native session mounted if a panel cannot load.
class PanelBoundary extends Component<{children: ReactNode; close: () => void}> {
  state = {failed: false}
  static getDerivedStateFromError() { return {failed:true} }
  render() {
    if (!this.state.failed) return this.props.children
    return <div className="story-panel-message" role="alert">
      故事工具暂时无法显示。请返回写作区，重新打开并核对项目里的记录。
      <button onClick={this.props.close}>返回写作区</button>
    </div>
  }
}

export function StoryWorkspace({tool, project, work, onClose, notice}: Props) {
  const ref = useRef<HTMLDialogElement>(null)
  const dirty = useRef(false)
  const composing = useRef(false)
  const [warning, warn] = useState('')
  useLayoutEffect(() => {
    const dialog = ref.current!
    dialog.showModal()
    return () => dialog.close()
  }, [])
  function requestClose() {
    if (composing.current) return
    if (dirty.current) {
      warn('请先保存修改或取消本次编辑。')
      return
    }
    onClose()
  }
  function changed(value:boolean) {
    dirty.current = value
    if (!value) warn('')
  }
  const shared = {projectId:project.id, documentId:work.documentId, onDirtyChange:changed, onClose:requestClose}
  return <dialog className="story-panel" ref={ref} aria-label={storyTools[tool]}
    onCompositionStartCapture={()=>{ composing.current = true }}
    onCompositionEndCapture={()=>{ composing.current = false }}
    onKeyDownCapture={event=>{
      if (event.key==='Escape' && (event.nativeEvent.isComposing || composing.current || event.repeat)) {
        event.preventDefault()
        event.stopPropagation()
      }
    }}
    onCancel={event=>{
      if (event.target !== ref.current) return
      event.preventDefault()
      requestClose()
    }}>
    <PanelBoundary close={onClose}>
      <Suspense fallback={<div className="story-panel-message" role="status">正在打开{storyTools[tool]}…</div>}>
        {tool==='events' && <Events {...shared} works={project.works}/>}
      </Suspense>
    </PanelBoundary>
    {(warning || notice) && <div className="story-panel-notice" role="status">{warning || notice}</div>}
  </dialog>
}
