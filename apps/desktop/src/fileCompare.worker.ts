import { findFileDifferences } from './fileDifferences'

// The worker receives no file identity or project information. Only offsets
// travel back to the dialog. Do not leak manuscript text through exceptions.
globalThis.onmessage = ({ data }: MessageEvent<[string, string, number?]>) => {
  try {
    globalThis.postMessage(findFileDifferences(...data))
  } catch {
    globalThis.postMessage(null)
  }
}
