import { useLayoutEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { ArcWorkspace } from '../src/arcs/ArcWorkspace'
import '../src/studio.css'

function Fixture() {
  const modal = useRef<HTMLDialogElement>(null)
  const [dirty, mark] = useState(false)
  const [work, select] = useState(1)
  const [open, show] = useState(true)
  useLayoutEffect(() => { if (open) modal.current!.showModal() }, [open])
  return <div className="studio" data-dirty={dirty}>
    <button onClick={() => select(id => id === 1 ? 2 : 1)}>切换测试作品</button>
    <button onClick={() => show(true)}>打开人物分析</button>
    {open && <dialog ref={modal} style={{inset:0,margin:0,padding:0,border:0,width:'100vw',height:'100dvh',maxWidth:'none',maxHeight:'none'}}
      onCancel={e => { e.preventDefault(); if (!dirty) show(false) }}>
      <ArcWorkspace projectId="synthetic" documentId={'doc'+work} workId={'work'+work} workTitle={'合成作品'+work}
        onClose={() => { if (!dirty) show(false) }} onDirtyChange={mark}/>
    </dialog>}
  </div>
}
createRoot(document.getElementById('root')!).render(<Fixture/>)
