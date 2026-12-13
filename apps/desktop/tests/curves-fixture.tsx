import { createRoot } from 'react-dom/client'
import { useState } from 'react'
import { CurveWorkspace } from '../src/curves/CurveWorkspace'
import '../src/studio.css'

declare global {interface Window {__curveHost:{projectId:string;documentId:string;workId:string;dirty:boolean;closed:boolean;blocked:number;requestClose:()=>void}}}
function Fixture(){
  const [open,setOpen]=useState(true)
  const host=window.__curveHost
  host.requestClose=()=>{if(host.dirty)host.blocked++;else{host.closed=true;setOpen(false)}}
  return <main className="studio"><button id="reopen-curves" onClick={()=>{host.closed=false;setOpen(true)}}>重开曲线</button>
    {open&&<CurveWorkspace projectId={host.projectId} documentId={host.documentId} workId={host.workId}
      onClose={()=>{host.closed=true;setOpen(false)}} onDirtyChange={value=>{host.dirty=value}}/>}
  </main>
}
createRoot(document.getElementById('root')!).render(<Fixture/>)
