import {useState} from 'react'
import {createRoot} from 'react-dom/client'
import {ExtensionsWorkspace} from '../src/extensions/ExtensionsWorkspace'
import '../src/studio.css'

function Fixture() {
  const [open, setOpen] = useState(true)
  const [revision, setRevision] = useState<number>()
  const [dirty, setDirty] = useState(false)
  return <main className="studio" data-dirty={dirty} style={{height: '100dvh', display: 'block'}}>
    <button onClick={() => setOpen(true)}>打开扩展</button>
    <button onClick={() => setRevision(previous => (previous ?? 2) + 1)}>更换当前保存版本</button>
    {open && <ExtensionsWorkspace projectId="project-synthetic" documentId="document-synthetic"
      chapterId={revision === undefined ? undefined : 'chapter-synthetic'} documentRevision={revision}
      onClose={() => { if (!dirty) setOpen(false) }} onDirtyChange={setDirty}/>}
  </main>
}

createRoot(document.getElementById('root')!).render(<Fixture/>)
