import { useEffect, useMemo, useState } from 'react'
import { divide, limitMessage, searchRisks, splitError, type Division, type Risks } from './longReview'
import { chapterLimit, type Part } from './split'

type Stage = {source:Part[]} & (
  {kind:'waiting'; names:ReadonlyMap<number,string>; risks:Risks} |
  {kind:'error'; message:string} |
  {kind:'ready'; division:Division}
)

export function useLongReview(source: Part[] | undefined, names: ReadonlyMap<number,string>) {
  const risks = useMemo(() => source ? searchRisks(source) : [],[source])
  const [stage, setStage] = useState<Stage>()
  const current = stage?.source === source ? stage : undefined
  const waiting = current?.kind === 'waiting' ? current : undefined
  const division = current?.kind === 'ready' ? current.division : undefined
  const full = !!source && source.length + risks.length > chapterLimit

  useEffect(() => {
    if (!waiting) return
    const {source, names, risks} = waiting
    let worker: Worker | undefined
    let stopped = false
    const stop = () => { stopped = true; worker?.terminate() }
    function finish(result: Stage) {
      if (stopped) return
      stop()
      setStage(previous => previous === waiting ? result : previous)
    }
    const fail = (message = splitError) => finish({source,kind:'error',message})
    try {
      worker = new Worker(new URL('./longChapter.worker.ts',import.meta.url),{type:'module'})
      worker.onmessage = ({data}: MessageEvent<number[][] | null>) => {
        if (stopped) return
        if (data === null) return fail('未找到安全的拆分位置。请保留原章或调整原稿。')
        try {
          finish({source,kind:'ready',division:divide(source,names,risks,data)})
        } catch (error) {
          fail(error instanceof Error && error.message === limitMessage ? limitMessage : splitError)
        }
      }
      worker.onmessageerror = () => fail()
      worker.onerror = event => { event.preventDefault(); fail() }
      worker.postMessage(risks.map(({index}) => source[index].text))
    } catch { fail() }
    return stop
  },[waiting])

  return {
    risks, division, waiting:!!waiting, full,
    message: full ? limitMessage : current?.kind === 'error' ? current.message : '',
    start() {
      if (source && !full && risks.length && !waiting && !division)
        setStage({source,kind:'waiting',names,risks})
    },
    reset() { setStage(undefined) },
  }
}
