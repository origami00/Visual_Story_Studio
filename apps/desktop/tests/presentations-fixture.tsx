import { useEffect,useState } from 'react'
import { createRoot } from 'react-dom/client'
import { invoke } from '@tauri-apps/api/core'
import { EventWorkspace } from '../src/events/EventWorkspace'
import { StructureWorkspace } from '../src/structure/StructureWorkspace'
import type { Project } from '../src/native'
import '../src/studio.css'
function Fixture(){
 const [data,setData]=useState<{project:Project;eventId:string;nodeId:string}>();const [mode,setMode]=useState('events');const [dirty,setDirty]=useState(false);const [attempt,setAttempt]=useState(0)
 useEffect(()=>{void invoke<typeof data>('story_fixture').then(setData)},[attempt])
 if(!data)return <p>正在准备合成项目…</p>
 const {project,eventId,nodeId}=data;const work=project.works[0]
 return <div className="studio" data-dirty={dirty}><header><button disabled={dirty} onClick={()=>setMode('events')}>打开事件面板</button><button disabled={dirty} onClick={()=>setMode('scenes')}>打开场序工作区</button><button disabled={dirty} onClick={async()=>{await invoke('fixture_reopen');setAttempt(n=>n+1)}}>重开合成项目</button></header>
 {mode==='events'&&<EventWorkspace key={attempt} projectId={project.id} documentId={work.documentId} works={project.works} initialEventId={eventId} onDirtyChange={setDirty} onClose={()=>setMode('closed')}/>}
 {mode==='scenes'&&<StructureWorkspace project={project} work={work} initialNodeId={nodeId} currentId={work.chapters[0].id} onClose={()=>setMode('closed')} onOpenChapter={()=>{}}/>}
 </div>
}
createRoot(document.getElementById('root')!).render(<Fixture/> )
