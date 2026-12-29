import { useEffect, useMemo, useState } from 'react'
import { sourceError, type Heading, type Scan, type SplitMode, type ScanRequest } from './split'

const whole: Heading[] = []

export function useSplitScan(text: string, mode: SplitMode, level: number):
  {headings?: Heading[]; error?: string; retry?: () => void} {
  const [attempt, retry] = useState(0)
  const [reply, setReply] = useState<{request: ScanRequest; result?: Scan}>()
  const request = useMemo(() => ({text,mode,level}),[text,mode,level,attempt])
  const invalid = useMemo(() => sourceError(text),[text])

  useEffect(() => {
    if (invalid || request.mode === 'single') return
    let worker: Worker | undefined
    let stopped = false
    function stop() {
      stopped = true
      worker?.terminate()
    }
    function finish(result?: Scan) {
      if (stopped) return
      stop()
      setReply({request,result})
    }
    try {
      worker = new Worker(new URL('./split.worker.ts',import.meta.url), {type:'module'})
      worker.onmessage = (event: MessageEvent<Scan>) => finish(event.data)
      worker.onmessageerror = () => finish()
      worker.onerror = event => { event.preventDefault(); finish() }
      worker.postMessage(request)
    } catch { finish() }
    return stop
  },[request,invalid])

  if (invalid) return {error:invalid}
  if (mode === 'single') return {headings:whole}
  // Changing the mode immediately invalidates both the old display and the
  // parent's submission, even before the effect has retired its worker.
  if (reply?.request !== request) return {}
  if (!reply.result) return {
    error:'暂时无法识别章节。请重试，或选择整篇一章。',
    retry:() => retry(n => n+1),
  }
  return reply.result
}
