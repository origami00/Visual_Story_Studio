import { scan, type Rule, type Source, type Report } from './scan'

const worker = globalThis as unknown as {
  onmessage: (e: MessageEvent<{sources: Source[]; rule?: Rule}>) => void
  postMessage: (report: Report) => void
}

worker.onmessage = ({data}) => worker.postMessage(scan(data.sources,data.rule))
