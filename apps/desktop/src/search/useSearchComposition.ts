import { useRef } from 'react'

// The native dialog owns cancel. The search panel also runs standalone.
// Track the full composition and the last marked key in either host.
export function useSearchComposition() {
  const composing = useRef(false)
  return {
    capture: {
      onCompositionStartCapture() { composing.current = true },
      onCompositionEndCapture() { composing.current = false },
    },
    active(event?: Event) {
      return composing.current || !!event && (
        'isComposing' in event && event.isComposing === true ||
        'keyCode' in event && event.keyCode === 229
      )
    },
  }
}
