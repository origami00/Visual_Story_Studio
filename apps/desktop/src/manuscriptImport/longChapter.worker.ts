import { splitLongChapter } from './longChapter'

// Return bounded offsets in the original, unnormalized string. The complete
// source stays in the review window until its author confirms a new work.
globalThis.onmessage = ({data}: MessageEvent<string[]>) => {
  const cuts: number[][] = []
  for (const text of data) {
    const pieces = splitLongChapter(text)
    if (!pieces || pieces.length < 2) {
      globalThis.postMessage(null)
      return
    }
    let offset = 0
    cuts.push(pieces.slice(0,-1).map(piece => offset += piece.length))
  }
  globalThis.postMessage(cuts)
}
