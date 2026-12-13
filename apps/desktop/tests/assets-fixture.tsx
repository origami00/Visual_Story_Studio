import { useLayoutEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { AssetWorkspace } from '../src/assets/AssetWorkspace'
import '../src/studio.css'

function Fixture() {
  const dialog = useRef<HTMLDialogElement>(null)
  const [open,display] = useState(true)
  const [dirty,mark] = useState(false)
  useLayoutEffect(() => { if (open) dialog.current!.showModal() },[open])
  return <div className="studio" data-dirty={dirty}><button type="button" onClick={()=>display(true)}>打开相册</button>
    {open && <dialog ref={dialog} style={{inset:0,margin:0,border:0,padding:0,width:'100vw',height:'100dvh',maxWidth:'none',maxHeight:'none'}}
      onCancel={e=>{e.preventDefault();if(!dirty)display(false)}}>
      <AssetWorkspace projectId="synthetic-project" workId="w" documentId="d" onDirtyChange={mark}
        onClose={()=>{if(!dirty)display(false)}}/>
    </dialog>}</div>
}
createRoot(document.getElementById('root')!).render(<Fixture/>)
