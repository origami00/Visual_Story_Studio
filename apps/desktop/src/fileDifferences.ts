// Offsets refer to the decoded files, before any textarea newline conversion.
export interface FileDifference {
  start: number
  end: number
  otherStart: number
  otherEnd: number
}

// Start small. The author can request progressively larger results.
// A full recheck at each step keeps the original suffix and alignment
// decisions intact. Bound the total work even for alternating 8 MiB files.
export const differenceLimits: readonly number[] = [100, 300, 1000, 3000, 10000]
const lookahead = 96 // each token contributes at most two points to the Uint8 row
const block = 8
const search = 4096

// Cheap, unambiguous boundaries for ordinary Chinese and ASCII prose. Older
// webviews without a segmenter keep uncertain clusters together as one span.
function simple(code: number) {
  return code <= 0x7f || code >= 0x4e00 && code <= 0x9fff || code >= 0x3000 && code <= 0x301f
}

function regional(text: string, at: number) {
  const cp = text.codePointAt(at)!
  return cp >= 0x1f1e6 && cp <= 0x1f1ff
}

// Rechecking thousands of short joins only needs one set of Unicode
// rules. Keep each Segments object (and its text) local to this resolver.
let graphemes: Intl.Segmenter | undefined
function side(text: string) {
  const segmenter = typeof Intl.Segmenter === 'function'
    ? (graphemes ??= new Intl.Segmenter('zh', { granularity: 'grapheme' })) : undefined
  let segments: Intl.Segments | undefined
  let runStart = 0, runEnd = 0
  function edge(at: number, forward: boolean) {
    while (at > 0 && at < text.length) {
      const a = text.charCodeAt(at - 1), b = text.charCodeAt(at)
      if (a === 13 && b === 10) return at + (forward ? 1 : -1)
      if (simple(a) && simple(b) || a === 13 || a === 10 || b === 13 || b === 10) break
      // ICU counts preceding regional indicators at each random query.
      // Cache the current run. Interior pairs occupy four UTF-16 units;
      // leave its edges to ICU for any preceding or trailing attachments.
      const unit = b >= 0xdc00 && b <= 0xdfff ? at - 1 : at
      if (regional(text, unit)) {
        if (unit < runStart || unit >= runEnd) {
          runStart = unit
          runEnd = unit + 2
          while (regional(text, runStart - 2)) runStart -= 2
          while (regional(text, runEnd)) runEnd += 2
        }
        const inside = (at - runStart) % 4
        const cut = at - inside + (forward && inside ? 4 : 0)
        if (cut > runStart && cut < runEnd) return cut
      }
      if (segmenter) {
        const item = (segments ??= segmenter.segment(text)).containing(at)!
        return forward && item.index < at ? item.index + item.segment.length : item.index
      }
      at += forward ? 1 : -1
    }
    return at
  }

  // Segment only a short window starting at a known boundary. Never trust
  // the last cluster of a clipped window (or a dangling high surrogate).
  function tokens(start: number, end: number) {
    const items: { at: number; text: string }[] = []
    // Ordinary prose has one code unit per grapheme except for CRLF.
    // Include one extra unit beyond even an all-CRLF run so a combining
    // mark just outside the window still sends us through the segmenter.
    if (segmenter && /^[\x00-\x7f\u3000-\u301f\u4e00-\u9fff\uff01-\uff5e]*$/u.test(
      text.slice(start, Math.min(end, start + 2 * lookahead + 1)))) {
      for (let at = start; at < end && items.length < lookahead;) {
        const value = text[at] === '\r' && text[at + 1] === '\n' ? '\r\n' : text[at]
        items.push({ at, text: value })
        at += value.length
      }
      return items
    }
    let stop = Math.min(end, start + 1024)
    if (stop < end && /[\ud800-\udbff]/u.test(text[stop - 1])) stop--
    if (segmenter) {
      for (const { index, segment } of segmenter.segment(text.slice(start, stop))) {
        if (stop < end && start + index + segment.length === stop) break
        items.push({ at: start + index, text: segment })
        if (items.length === lookahead) break
      }
    } else {
      for (let at = start; at < stop && items.length < lookahead;) {
        const next = edge(at + 1, true)
        if (next > stop) break
        items.push({ at, text: text.slice(at, next) })
        at = next
      }
    }
    return items
  }
  return { text, edge, tokens }
}

// Reuse one resolver for every offset in this text. At a valid boundary
// both directions return the original offset, otherwise round down or up.
export function fileBoundary(text: string): (at: number, forward: boolean) => number {
  return side(text).edge
}

type Side = ReturnType<typeof side>

// Trim only the shared suffix whose start is a boundary on both sides.
// An odd extra regional indicator can offset every flag in an entire run.
function commonSuffix(a: Side, b: Side, start: number) {
  const x = a.text.length, y = b.text.length
  let n = 0
  while (x - n > start && y - n > start && a.text.charCodeAt(x - n - 1) === b.text.charCodeAt(y - n - 1)) n++
  // Advance to the first shared cut, including past any combining marks
  // attached to the last flag. Each iteration discards a nonempty span.
  while (n > 0) {
    const at = x - n
    const left = x - a.edge(at, true), right = y - b.edge(y - n, true)
    if (left === right) return left
    const skip = n - Math.min(left, right)
    n -= skip
    // Advancing one indicator on just one side proves opposite pairing.
    if (skip === 2 && regional(a.text, at)) {
      while (n >= 2 && regional(a.text, x - n)) n -= 2
    }
  }
  return 0
}

// A bounded longest common subsequence. Only the first matching pair is
// needed, so one row suffices. Prefer nearby matches when text repeats.
function nearby(a: Side, b: Side, gap: FileDifference) {
  const left = a.tokens(gap.start, gap.end), right = b.tokens(gap.otherStart, gap.otherEnd)
  // Keep one representation throughout a window. A CRLF gets the first
  // value above the UTF-16 range. If either side has any other multi-unit
  // grapheme, compare the original strings on both sides.
  const unit = ({ text }: { text: string }) => text.length === 1 || text === '\r\n'
  const code = ({ text }: { text: string }) => text.length === 1 ? text.charCodeAt(0) : 0x10000
  const codes = left.every(unit) && right.every(unit) ? right.map(code) : undefined
  const row = new Uint8Array(right.length + 1)
  let best = 0, distance = Infinity, drift = Infinity
  let match: [number, number] | undefined
  for (let i = left.length - 1; i >= 0; i--) {
    // Repeated punctuation or blank lines should not outweigh the words
    // on either side when a paragraph is rewrapped.
    const weight = /^[\p{Punctuation}\p{White_Space}]/u.test(left[i].text) ? 1 : 2
    const token = codes && code(left[i])
    let diagonal = 0
    for (let j = right.length - 1; j >= 0; j--) {
      const below = row[j]
      if (codes ? token === codes[j] : left[i].text === right[j].text) {
        row[j] = diagonal + weight
        // On a long run of identical letters a replacement can also look
        // like an insertion. At equal distance prefer aligned suffixes.
        const cost = Math.max(i, j)
        const shift = Math.abs((gap.end - left[i].at) - (gap.otherEnd - right[j].at))
        if (row[j] > best || row[j] === best && (cost < distance || cost === distance && shift < drift)) {
          best = row[j]
          distance = cost
          drift = shift
          match = [left[i].at, right[j].at]
        }
      } else row[j] = Math.max(below, row[j + 1])
      diagonal = below
    }
  }
  if (best < 8 && Math.max(gap.end - gap.start, gap.otherEnd - gap.otherStart) > lookahead) {
    return passage(a, b, gap) ?? match
  }
  return match
}

// Longer insertions and rewrites can hide the next unchanged passage beyond
// the small alignment window. Probe bounded literal blocks, then extend the
// winning match left and move its start to a whole grapheme on both sides.
function passage(a: Side, b: Side, gap: FileDifference) {
  const x = Math.min(gap.end, gap.start + search)
  const y = Math.min(gap.otherEnd, gap.otherStart + search)
  const anchors = new Map<string, number>()
  for (let i = gap.start; i <= x - block; i += block) {
    const key = a.text.slice(i, i + block)
    if (!anchors.has(key)) anchors.set(key, i)
  }
  let distance = Infinity, left = 0, right = 0
  for (let j = gap.otherStart; j <= y - block && j - gap.otherStart < distance; j++) {
    const i = anchors.get(b.text.slice(j, j + block))
    if (i === undefined) continue
    const cost = i - gap.start + j - gap.otherStart
    if (cost < distance) { distance = cost; left = i; right = j }
  }
  if (!Number.isFinite(distance)) return
  const end = left + block
  while (left > gap.start && right > gap.otherStart && a.text[left - 1] === b.text[right - 1]) { left--; right-- }
  while (left < end) {
    const skip = Math.max(a.edge(left, true) - left, b.edge(right, true) - right)
    if (!skip) return [left, right] as const
    left += skip
    right += skip
  }
}

// Advance monotonically over equal text. Each change gets a fixed local
// search budget. If there is another difference, the last range covers
// everything remaining up to the verified common suffix.
export function findFileDifferences(manuscript: string, reference: string, limit = differenceLimits[0]) {
  if (!differenceLimits.includes(limit)) throw Error('无法使用此对照范围。')
  const ranges: FileDifference[] = []
  if (manuscript === reference) return { ranges, truncated: false }
  const a = side(manuscript), b = side(reference)
  let i = 0, j = 0, end = manuscript.length, otherEnd = reference.length
  while (i < end || j < otherEnd) {
    let n = 0
    while (i + n < end && j + n < otherEnd && manuscript.charCodeAt(i + n) === reference.charCodeAt(j + n)) n++
    const same = Math.min(a.edge(i + n, false) - i, b.edge(j + n, false) - j)
    i += same
    j += same
    if (i === end && j === otherEnd) break
    if (!ranges.length) {
      const suffix = commonSuffix(a, b, i)
      end -= suffix
      otherEnd -= suffix
    } else if (!same || ranges.length === limit) {
      // A block probe may have matched only a fragment of a giant cluster.
      // Fold the remainder into the last change rather than losing any text.
      const last = ranges[ranges.length - 1]
      last.end = end
      last.otherEnd = otherEnd
      return { ranges, truncated: same > 0 && ranges.length === limit }
    }
    const gap = { start: i, end, otherStart: j, otherEnd }
    ranges.push(gap)
    if (i === end || j === otherEnd) break
    const next = nearby(a, b, gap)
    if (!next || next[0] === i && next[1] === j) break
    i = gap.end = next[0]
    j = gap.otherEnd = next[1]
  }
  return { ranges, truncated: false }
}
