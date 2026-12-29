import { scanHeadings, type Scan, type ScanRequest } from './split'

const worker = globalThis as unknown as {
  onmessage: (e: MessageEvent<ScanRequest>) => void
  postMessage: (report: Scan) => void
}

worker.onmessage = ({data}) => worker.postMessage(scanHeadings(data))
