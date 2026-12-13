import { useLayoutEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { TimelineWorkspace } from '../src/timelines/TimelineWorkspace'
import '../src/studio.css'

function Fixture() {
  const dialog = useRef<HTMLDialogElement>(null)
  const [dirty,mark] = useState(false)
  const [open,show] = useState(true)
  useLayoutEffect(()=>{ if(open) dialog.current!.showModal() },[open])
  return <div className="studio" data-dirty={dirty}><button type="button" onClick={()=>show(true)}>打开时空</button>
    {open && <dialog ref={dialog} style={{position:'fixed',inset:0,margin:0,width:'100vw',height:'100dvh',maxWidth:'none',maxHeight:'none',padding:0,border:0}}
      onCancel={e=>{e.preventDefault();if(!dirty)show(false)}}>
      <TimelineWorkspace projectId="synthetic-project" documentId="synthetic-document" onClose={()=>{if(!dirty)show(false)}} onDirtyChange={mark}/>
    </dialog>}</div>
}
createRoot(document.getElementById('root')!).render(<Fixture/>)
