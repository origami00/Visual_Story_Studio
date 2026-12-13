import {useState} from 'react'
import {createRoot} from 'react-dom/client'
import {InterchangeWorkspace} from '../src/interchange/InterchangeWorkspace'
import '../src/studio.css'

function Fixture() {
  const [dirty, setDirty] = useState(false)
  const [revision, increment] = useState(5)
  const [opened, setOpened] = useState('')
  return <main className="studio" data-dirty={dirty} style={{height: '100dvh', display: 'block'}}>
    <button onClick={() => increment(value => value + 1)}>切换原稿版本</button>
    <p data-opened>{opened}</p>
    <div style={{height: 'calc(100% - 30px)'}}>
      <InterchangeWorkspace projectId="project-synthetic" workId="work-synthetic" documentId="document-synthetic"
        documentRevision={revision} onClose={() => setOpened('关闭')}
        onImported={snapshot => setOpened(snapshot.documentId)} onDirtyChange={setDirty}/>
    </div>
  </main>
}

createRoot(document.getElementById('root')!).render(<Fixture/>)
