import { createWorkSearchSession, type WorkSearchPageOptions, type WorkSearchSnapshot } from './workSearch'

// Keep a single snapshot in a dedicated worker. Caller terminates the worker on
// close, source changes or superseded searches; results carry the request token.
// No DOM, persistence, native invocation or mutation of manuscript text.
type Request =
  | {kind: 'snapshot'; requestId: string; snapshot: WorkSearchSnapshot; options?: WorkSearchPageOptions}
  | {kind: 'page'; requestId: string; options?: WorkSearchPageOptions}
  | {kind: 'count'; requestId: string}
let current: ReturnType<typeof createWorkSearchSession> | null = null
const scope = globalThis as unknown as {
  onmessage: (event: MessageEvent<Request>) => void
  postMessage: (message: unknown) => void
}
scope.onmessage = (event: MessageEvent<Request>) => {
  const request = event.data
  try {
    if (request.kind === 'snapshot') current = createWorkSearchSession(request.snapshot)
    if (!current) throw new Error('请先建立查找快照。')
    if (request.kind === 'count') {
      scope.postMessage({requestId: request.requestId, count: current.count()})
      return
    }
    scope.postMessage({requestId: request.requestId, page: current.page(request.options)})
  } catch (error) {
    scope.postMessage({requestId: request.requestId, error: error instanceof Error ? error.message : '查找失败。'})
  }
}
