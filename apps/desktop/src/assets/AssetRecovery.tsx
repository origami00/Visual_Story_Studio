import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { listAssetRecovery, type RecoveryList } from './api'
import { sizeLabel } from './display'

export function AssetRecovery({projectId,close,choose}:{
  projectId:string; close:()=>void; choose:(key:string)=>void
}) {
  const dialog=useRef<HTMLDialogElement>(null)
  const [run,setRun]=useState(0)
  const [result,setResult]=useState<RecoveryList|null>(null)
  const [error,setError]=useState(false)
  useLayoutEffect(()=>{
    const modal=dialog.current!
    modal.showModal()
    return ()=>modal.close()
  },[])
  useEffect(()=>{
    let active=true
    setResult(null);setError(false)
    listAssetRecovery(projectId).then(data=>{if(active)setResult(data)})
      .catch(()=>{if(active)setError(true)})
    return ()=>{active=false}
  },[projectId,run])

  return <dialog ref={dialog} className="ev-dialog asset-dialog" aria-label="找回未登记素材"
    onCancel={e=>{e.preventDefault();e.stopPropagation();close()}}>
    <div className="ev-dialog-head"><h2>找回未登记素材</h2><button type="button" onClick={close}>关闭</button></div>
    <p>核对中断导入留下的项目副本。选定文件后，可以登记为独立资产或追加到已有资产。</p>
    {error ? <p role="alert">无法核对项目素材目录，请检查访问权限。</p> :
      !result ? <p role="status">正在核对文件指纹…</p> : <>
        {!result.candidates.length && <p role="status">没有可登记的项目副本。</p>}
        {result.rejected>0 && <p role="alert">有 {result.rejected} 项未能通过文件身份或指纹核验。请保留文件以便核对。</p>}
        <ul className="asset-recovery-list">{result.candidates.map(item=><li key={item.key}>
          <strong>{item.mimeType} · {sizeLabel(item.size)}</strong><code>{item.sha256}</code>
          <button type="button" onClick={()=>choose(item.key)}>选择此副本</button>
        </li>)}</ul>
      </>}
    {(result||error) && <button type="button" onClick={()=>setRun(n=>n+1)}>重新扫描</button>}
  </dialog>
}
