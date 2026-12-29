import { useEffect, useState, type ComponentType, type ReactNode } from 'react'
import { Dialog } from './UI'

// Load only tools the author opens. While a chunk is pending keep the window
// modal and cancellable, without unmounting the underlying manuscript or its
// autosave queue. A late completion must never reopen a dismissed dialog.
export function deferredDialog<Props extends {onClose:()=>void}>(
  title: string, load: () => Promise<ComponentType<Props>>,
  fallback?: (props: Props, failed: boolean) => ReactNode,
) {
  return deferredPanel(load, fallback ?? ((props, failed) => (
    <Dialog title={failed ? '工具未能打开' : '正在打开工具'} close={props.onClose} busy={false}>
      {failed ? <p role="alert">未能加载「{title}」。请返回写作区，保存后再试。</p> :
        <p role="status">正在打开「{title}」…</p>}
      <div className="dialog-actions"><button onClick={props.onClose}>{failed ? '返回写作区' : '取消'}</button></div>
    </Dialog>
  )))
}

// A reading pane lives beside an active manuscript. It needs an inline loading
// state, with the same late-completion and dismissal guarantees as a dialog.
export function deferredPanel<Props extends object>(
  load: () => Promise<ComponentType<Props>>,
  fallback: (props: Props, failed: boolean) => ReactNode,
) {
  let loaded: ComponentType<Props> | undefined
  return function DeferredPanel(props: Props) {
    const [Panel, setPanel] = useState(() => loaded)
    const [failed, setFailed] = useState(false)
    useEffect(() => {
      if (Panel) return
      let dismissed = false
      load().then(component => {
        loaded = component
        if (!dismissed) setPanel(() => component)
      }, () => { if (!dismissed) setFailed(true) })
      return () => { dismissed = true }
    }, [Panel])
    if (Panel) return <Panel {...props}/>
    return fallback(props, failed)
  }
}
