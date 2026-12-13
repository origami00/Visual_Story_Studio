import { useLayoutEffect, useRef, useState } from 'react'
import {createRoot} from 'react-dom/client'
import {ShotWorkspace} from '../src/shots/ShotWorkspace'
import '../src/studio.css'

function Fixture() {
  const [open,setOpen]=useState(true), [dirty,setDirty]=useState(false)
  const dialog=useRef<HTMLDialogElement>(null)
  const ids=(window as unknown as {shotFixture:{projectId:string;workId:string;documentId:string;initialBoardId?:string;initialCardId?:string}}).shotFixture
  useLayoutEffect(()=>{if(open)dialog.current!.showModal()},[open])
  return <main className="studio" data-dirty={dirty}><button onClick={()=>setOpen(true)}>打开制作镜头</button>
    {open && <dialog ref={dialog} onCancel={e=>{e.preventDefault();if(!dirty)setOpen(false)}}
      style={{inset:0,margin:0,border:0,padding:0,width:'100vw',height:'100dvh',maxWidth:'none',maxHeight:'none'}}>
      <ShotWorkspace {...ids} onClose={()=>{if(!dirty)setOpen(false)}} onDirtyChange={setDirty}/></dialog>}</main>
}
createRoot(document.getElementById('root')!).render(<Fixture/>)
