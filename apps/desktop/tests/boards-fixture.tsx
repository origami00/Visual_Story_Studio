import { useLayoutEffect, useRef, useState } from 'react'
import {createRoot} from 'react-dom/client'
import {BoardWorkspace} from '../src/boards/BoardWorkspace'
import '../src/studio.css'

function Fixture() {
  const [open,setOpen]=useState(true), [dirty,setDirty]=useState(false)
  const dialog=useRef<HTMLDialogElement>(null)
  const ids=(window as unknown as {boardFixture:{projectId:string;workId:string;documentId:string}}).boardFixture
  useLayoutEffect(()=>{if(open)dialog.current!.showModal()},[open])
  return <main className="studio" data-dirty={dirty}><button onClick={()=>setOpen(true)}>打开故事板</button>
    {open && <dialog ref={dialog} onCancel={e=>{e.preventDefault();if(!dirty)setOpen(false)}}
      style={{inset:0,margin:0,border:0,padding:0,width:'100vw',height:'100dvh',maxWidth:'none',maxHeight:'none'}}>
      <BoardWorkspace {...ids} onClose={()=>{if(!dirty)setOpen(false)}} onDirtyChange={setDirty}/></dialog>}</main>
}
createRoot(document.getElementById('root')!).render(<Fixture/>)
