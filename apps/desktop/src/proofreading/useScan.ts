import { useEffect, useMemo, useState } from 'react'
import type { Chapter } from '../native'
import { maxUnits, type Report, type Rule } from './scan'

type Run = { chapters: Chapter[]; rule?: Rule; scope: string; attempt: number }
type Response = { request: Run; report?: Report; error?: string }

export function useScan(chapters: Chapter[], scope: string, rule?: Rule) {
  const [attempt, setAttempt] = useState(0)
  const [reply, setReply] = useState<Response>()
  const request = useMemo(() => ({chapters,rule,scope,attempt}), [chapters,rule,scope,attempt])

  useEffect(() => {
    // Restrict the work sent to the worker before cloning strings. A chapter
    // boundary duplicate belongs to its second occurrence even in single mode.
    const selected = scope ? chapters.findIndex(ch => ch.id === scope) : -1
    if (scope && selected < 0) {
      setReply({request,error:'这一章已不可用，请重新选择。'})
      return
    }
    const prior = selected > 0 && (!rule || rule === 'duplicate')
    const range = scope ? chapters.slice(selected - Number(prior), selected + 1) : chapters
    if (range.reduce((n,ch) => n + ch.text.length, 0) > maxUnits) {
      setReply({request,error:!scope && chapters.length > 1 ? '文稿太长，请按单章检查。' : '本次范围超过长度限制，未检查。'})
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
      worker.postMessage({sources:range.map(({id,text},i) => ({id,text,contextOnly:prior && i === 0})),rule})
    } catch {
      finish()
    }
    return () => { closed = true; worker?.terminate() }
  }, [request,chapters,rule,scope])

  const result = reply?.request === request ? reply : undefined
  return {report:result?.report,error:result?.error,retry:() => setAttempt(n => n+1)}
}
