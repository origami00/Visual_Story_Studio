// Project search limits one record (metadata plus the stored JSON) to 8 MiB.
// Even an empty title costs 419 bytes of metadata. Leave 1 KiB for the
// actual title and future revision numbers without mirroring the search SQL.
const recordLimit = 8 * 1024 * 1024
const wrapper = '{"text":""}'.length
const maximum = recordLimit - 419 - wrapper
const budget = recordLimit - 1024 - wrapper

// UTF-8 bytes inside a JSON string. Count escapes without materialising the
// escaped manuscript or building an array of character or paragraph offsets.
function width(cp: number) {
  if (cp < 32) return cp === 8 || cp === 9 || cp === 10 || cp === 12 || cp === 13 ? 2 : 6
  if (cp < 128) return cp === 34 || cp === 92 ? 2 : 1
  if (cp < 0x800) return 2
  if (cp >= 0xd800 && cp <= 0xdfff) return 6
  return cp < 0x10000 ? 3 : 4
}

function bytes(text: string, start = 0, end = text.length) {
  let size = 0
  for (let i = start; i < end; i++) {
    const cp = text.codePointAt(i)!
    size += width(cp)
    if (cp > 0xffff) i++
  }
  return size
}

export function chapterRisk(text: string): 'over' | 'near' | null {
  if (text.length * 6 <= budget) return null
  if (text.length > maximum) return 'over'
  const size = bytes(text)
  return size > maximum ? 'over' : size > budget ? 'near' : null
}

function previous(text: string, at: number) {
  const c = text.charCodeAt(at-1)
  return at > 1 && c >= 0xdc00 && c <= 0xdfff ? at-2 : at-1
}

// Older webviews without Intl.Segmenter: keep combining marks, variation
// selectors, skin tones, tag characters, ZWJ sequences and flag pairs intact.
const attached = /[\p{Grapheme_Extend}\p{Mark}\p{Emoji_Modifier}\u200d]/u
const regional = (cp: number) => cp >= 0x1f1e6 && cp <= 0x1f1ff
function boundary(text: string, at: number) {
  if (!at || at === text.length) return true
  const left = text.codePointAt(previous(text,at))!
  const right = text.codePointAt(at)!
  if (left === 13 && right === 10 || left === 0x200d || attached.test(String.fromCodePoint(right))) return false
  if (regional(left) && regional(right)) {
    let start = at
    while (start >= 2 && regional(text.codePointAt(start-2)!)) start -= 2
    return (at-start) % 4 === 0
  }
  return true
}

function cluster(text: string, at: number, segments?: Intl.Segments) {
  if (segments) {
    const glyph = segments.containing(at)!
    return [glyph.index,glyph.index+glyph.segment.length]
  }
  let left = at, right = at
  while (!boundary(text,left)) left = previous(text,left)
  while (!boundary(text,right)) right += text.codePointAt(right)! > 0xffff ? 2 : 1
  return [left,right]
}

function graphemes(text: string) {
  return typeof Intl.Segmenter === 'function' && /[^\x00-\x7f]/u.test(text)
    ? new Intl.Segmenter('zh',{granularity:'grapheme'}).segment(text) : undefined
}

// Only for worker suggestions on the current 8 MiB source, whose permitted
// characters cost at most twice their UTF-8 size after JSON escaping. Eight
// cuts leave room for awkward clusters and bound work on a malformed reply.
export function safeChapterCuts(text: string, cuts: readonly number[]): boolean {
  if (!Array.isArray(cuts) || !cuts.length || cuts.length > 8) return false
  let previous = 0
  for (const at of cuts) {
    if (!Number.isSafeInteger(at) || at <= previous || at >= text.length ||
        /[\udc00-\udfff]/u.test(text.charAt(at))) return false
    previous = at
  }
  const segments = graphemes(text)
  return cuts.every(at => segments ? segments.containing(at)?.index === at : boundary(text,at))
}

const sentence = '。！？!?…；;.'
const closing = '”’」』）》】'
function preference(text: string, at: number) {
  const c = text[at-1]
  if (c === '\r' || c === '\n') return 4
  if (sentence.includes(c)) return closing.includes(text[at]) ? 0 : 3
  if (closing.includes(c) && sentence.includes(text[at-2])) return 3
  if ('，、：,:'.includes(c)) return 2
  return c === ' ' || c === '　' || c === '\t' ? 1 : 0
}

// Balance by escaped bytes, favouring natural breaks within 10% of the
// target. Keep enough room for the rest and avoid whitespace-only parts
// when possible. No substring is trimmed in the returned chapters.
function cut(text: string, start: number, remaining: number, segments?: Intl.Segments) {
  const count = Math.ceil(remaining / budget)
  const minimum = remaining - (count-1) * budget
  const target = remaining / count
  const tolerance = target / 10
  const first = text.length - text.slice(start).trimStart().length
  const last = text.trimEnd().length
  function score(at: number, size: number) {
    const distance = Math.abs(size - target)
    const rank = distance <= tolerance ? preference(text,at) : 0
    // A cut below minimum forces another part. These two penalties each
    // outweigh all lower priorities (blank part, break type, distance).
    return distance - rank * tolerance + (size < minimum ? 4*budget : 0) +
      (at <= first || at >= last ? 2*budget : 0)
  }
  let best = Infinity, at = start, amount = 0, size = 0
  for (let i = start; i < text.length;) {
    const cp = text.codePointAt(i)!
    i += cp > 0xffff ? 2 : 1
    size += width(cp)
    if (size > budget) break
    if (cp === 13 && text.charCodeAt(i) === 10) continue
    const cost = score(i,size)
    if (cost < best) { best = cost; at = i; amount = size }
    if (size > target + tolerance && (i > first || i >= last)) break
  }
  // Random access only at the winning position. Iterating a whole chapter
  // through Intl would create millions of temporary SegmentData objects.
  const [left,right] = cluster(text,at,segments)
  if (left === at) return {at,amount}
  const before = amount - bytes(text,left,at)
  const after = amount + bytes(text,at,right)
  if (right < text.length && after <= budget &&
      (left === start || score(right,after) < score(left,before))) return {at:right,amount:after}
  return {at:left,amount:before}
}

export function splitLongChapter(text: string): string[] | null {
  let remaining = bytes(text)
  if (remaining <= budget) return [text]
  const segments = graphemes(text)
  const parts: string[] = []
  let start = 0
  while (remaining > budget) {
    const {at,amount} = cut(text,start,remaining,segments)
    if (at <= start) return null // a single indivisible cluster exceeds the budget
    parts.push(text.slice(start,at))
    start = at
    remaining -= amount
  }
  parts.push(text.slice(start))
  return parts
}
