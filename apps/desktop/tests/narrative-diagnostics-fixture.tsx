import {useEffect,useState} from 'react'
import {createRoot} from 'react-dom/client'
import {invoke} from '@tauri-apps/api/core'
import {NarrativeDiagnosticsWorkspace} from '../src/narrativeDiagnostics/NarrativeDiagnosticsWorkspace'
import type {DiagnosticLocation} from '../src/narrativeDiagnostics/types'
function Fixture(){const [scope,setScope]=useState<{projectId:string;documentId:string;workId:string}>();const [open,setOpen]=useState(true);const [protectedRequest,protect]=useState(false);const [locations,setLocations]=useState<DiagnosticLocation[]>([])
 useEffect(()=>{void invoke<typeof scope>('diagnostic_fixture').then(setScope)},[])
 return <><button type="button" disabled={protectedRequest} onClick={()=>setOpen(true)}>打开叙事诊断</button><output data-testid="locations">{JSON.stringify(locations)}</output>{scope&&open&&<NarrativeDiagnosticsWorkspace {...scope} onDirtyChange={protect} onClose={()=>setOpen(false)} onLocate={location=>{if(protectedRequest)throw new Error('定位前宿主保护未解除');setLocations(old=>[...old,location]);setOpen(false)}}/>}</>}
createRoot(document.getElementById('root')!).render(<Fixture/> )
