import { useEffect, useMemo, useState } from 'react'
import type { Chapter } from '../native'
import { maxUnits, type Report, type Rule } from './scan'

type Run = { chapters: Chapter[]; rule?: Rule; attempt: number }
type Response = { request: Run; report?: Report; error?: string }

export function useScan(chapters: Chapter[], rule?: Rule) {
  const [attempt, setAttempt] = useState(0)
  const [reply, setReply] = useState<Response>()
  const request = useMemo(() => ({chapters,rule,attempt}), [chapters,rule,attempt])

  useEffect(() => {
    if (chapters.reduce((n,ch) => n + ch.text.length, 0) > maxUnits) {
      setReply({request,error:chapters.length > 1 ? '文稿太长，请按单章检查。' : '本章超过单次检查的长度限制，未检查。'})
      return
    }
    let worker: Worker | undefined
    let closed = false
    const finish = (answer?: Report) => {
      if (closed) return
      closed = true
      worker?.terminate()
      if (answer) setReply({request, report:answer})
      else setReply({request, error:'校对未能完成。请重试，或缩小检查范围。'})
    }
    try {
      worker = new Worker(new URL('./proof.worker.ts', import.meta.url), {type:'module'})
      worker.onmessage = (event: MessageEvent<Report>) => finish(event.data)
      worker.onmessageerror = () => finish()
      worker.onerror = event => { event.preventDefault(); finish() }
      worker.postMessage({sources: chapters.map(({id,text}) => ({id,text})),rule})
    } catch {
      finish()
    }
    return () => { closed = true; worker?.terminate() }
  }, [request,chapters,rule])

  const result = reply?.request === request ? reply : undefined
  return {report:result?.report,error:result?.error,retry:() => setAttempt(n => n+1)}
}
