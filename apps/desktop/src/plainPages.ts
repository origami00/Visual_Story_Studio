// When a comparison cannot be computed the author can still read both
// originals. Store boundaries only, and keep CRLF and UTF-16 pairs intact.
const PAGE = 4096
export function plainBoundaries(text: string) {
  const stops = [0]
  let cursor = 0
  while (cursor < text.length) {
    let end = Math.min(text.length, cursor + PAGE)
    if (end < text.length) {
      const last = text.charCodeAt(end - 1)
      const next = text.charCodeAt(end)
      if ((last === 13 && next === 10) ||
          (last >= 0xd800 && last <= 0xdbff && next >= 0xdc00 && next <= 0xdfff)) end--
    }
    stops.push(end)
    cursor = end
  }
  if (!text.length) stops.push(0)
  return stops
}
