import { useEffect, useRef } from 'react'
import { listen } from '@tauri-apps/api/event'
import { windowsApi,type Locate } from './api'

export function useWorkspaceLocation(onLocate:(request:Locate)=>Promise<boolean>) {
  const latest = useRef(onLocate)
  latest.current = onLocate
  useEffect(()=>{
    let active = true
    let remove:(()=>void)|undefined
    void listen<Locate>('vss:workspace-locate', async ({payload})=>{
      if (!active) return
      let accepted = false
      try { accepted = await latest.current(payload) }
      finally { void windowsApi.located(payload,accepted).catch(()=>{}) }
    }).then(stop=>{if (active) remove=stop; else stop()}).catch(()=>{})
    return ()=>{active=false; remove?.()}
  },[])
}
