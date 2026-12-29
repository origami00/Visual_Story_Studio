import { invoke } from '@tauri-apps/api/core'
import { useRef, useState } from 'react'
import { native, type Project, type Work } from '../native'
import type { Writer } from '../useWriter'
import { confirmImport, refused, type Request } from './model'

const uncertain = '暂时无法核对导入结果。作品可能已经保存，请重试原导入。'

// The editor owns the save barrier and the final switch. Only the readback
// can become editable. An ambiguous receipt freezes the exact original input
// and its command ID, including across a subsequent definite refusal.
export function useImport(writer: Writer, project: Project, onImported: (count:number)=>void) {
  const [pending, setPending] = useState<Request>()
  const sending = useRef(false)

  async function send(request: Request) {
    if (sending.current || (pending && pending !== request)) return
    sending.current = true
    let dispatched = false
    let rejection: string | undefined
    try {
      const accepted = await writer.navigateDocument(async () => {
        dispatched = true
        let receipt: Work
        try {
          receipt = await invoke<Work>('import_manuscript', {projectId:project.id,request})
        } catch (error) {
          if (!pending) rejection = refused(error)
          throw Error(rejection || uncertain)
        }
        try {
          const after = await native.refreshProject(project.id)
          return confirmImport(project,request,receipt,after)
        } catch {
          throw Error(uncertain)
        }
      }, () => onImported(request.chapters.length), project.id)
      if (!accepted && dispatched && !rejection) setPending(request)
    } finally {
      sending.current = false
    }
  }
  return { pending, sending, send }
}
