import { useLayoutEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { EventWorkspace } from '../src/events/EventWorkspace'
import '../src/studio.css'

const works = [{id: 'work-a', title: '合成作品甲'}, {id: 'work-b', title: '合成作品乙'}]

function Fixture() {
  const dialog = useRef<HTMLDialogElement>(null)
  const [dirty, setDirty] = useState(false)
  const [open, setOpen] = useState(true)
  useLayoutEffect(() => {
    if (open) dialog.current!.showModal()
  }, [open])
  return <div className="studio" data-dirty={dirty}>
    <button type="button" onClick={() => setOpen(true)}>打开事件编辑器</button>
    {open && <dialog ref={dialog} style={{margin: 0, width: '100vw', height: '100dvh', maxWidth: 'none', maxHeight: 'none', padding: 0, border: 0}}
      onCancel={e => { e.preventDefault(); if (!dirty) setOpen(false) }}>
      <EventWorkspace projectId="project-fixture" documentId="document-fixture" works={works}
        onDirtyChange={setDirty} onClose={() => { if (!dirty) setOpen(false) }}/>
    </dialog>}
  </div>
}

createRoot(document.getElementById('root')!).render(<Fixture/>)
