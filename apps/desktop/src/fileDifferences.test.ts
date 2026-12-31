import { describe, expect, it, vi } from 'vitest'
import { fileBoundary, findFileDifferences } from './fileDifferences'

const segmenter = new Intl.Segmenter('zh', { granularity: 'grapheme' })

// Independently apply every replacement to the left file. Validate both
// offsets of every unchanged gap as well as the literal reconstructed text.
function checked(left: string, right: string) {
  const result = findFileDifferences(left, right)
  const { ranges, truncated } = result
  expect(ranges.length).toBeLessThanOrEqual(100)
  expect(!ranges.length).toBe(left === right)
  if (truncated) expect(ranges).toHaveLength(100)
  const a = segmenter.segment(left), b = segmenter.segment(right)
  const boundary = (segments: Intl.Segments, text: string, at: number) =>
    at === text.length || segments.containing(at)?.index === at
  let i = 0, j = 0, recovered = ''
  for (const [k, { start, end, otherStart, otherEnd }] of ranges.entries()) {
    expect(start >= i && end >= start && otherStart >= j && otherEnd >= otherStart).toBe(true)
    if (k) expect(start > i && otherStart > j).toBe(true)
    expect(boundary(a, left, start) && boundary(a, left, end)).toBe(true)
    expect(boundary(b, right, otherStart) && boundary(b, right, otherEnd)).toBe(true)
    expect(left.slice(i, start)).toBe(right.slice(j, otherStart))
    expect(left.slice(start, end)).not.toBe(right.slice(otherStart, otherEnd))
    recovered += left.slice(i, start) + right.slice(otherStart, otherEnd)
    i = end
    j = otherEnd
  }
  expect(left.slice(i)).toBe(right.slice(j))
  expect(recovered + left.slice(i)).toBe(right)
  return result
}

function changes(left: string, right: string) {
  return checked(left, right).ranges.map(({ start, end, otherStart, otherEnd }) =>
    [left.slice(start, end), right.slice(otherStart, otherEnd)])
}

describe('literal manuscript and reference file differences', () => {
  it('distinguishes equality from a missing file body, leading BOM, or a different ending', () => {
    for (const text of ['', ' \t\r\n', '重复\r\n𠮷👩🏿‍💻e\u0301']) {
      expect(checked(text, text)).toEqual({ ranges: [], truncated: false })
    }
    expect(changes('', '甲\n')).toEqual([['', '甲\n']])
    expect(changes('甲\n', '')).toEqual([['甲\n', '']])
    expect(changes('\ufeff首尾', '首尾\n')).toEqual([['\ufeff', ''], ['', '\n']])
    expect(changes('正文\r', '正文\r\n')).toEqual([['\r', '\r\n']])
    expect(changes('正文\n', '正文')).toEqual([['\n', '']])
  })

  it('reports replacements and both directions of a zero-width gap at raw offsets', () => {
    expect(checked('甲旧乙删丙丁尾', '甲新乙丙增丁尾')).toEqual({
      ranges: [
        { start: 1, end: 2, otherStart: 1, otherEnd: 2 },
        { start: 3, end: 4, otherStart: 3, otherEnd: 3 },
        { start: 5, end: 5, otherStart: 4, otherEnd: 5 },
      ],
      truncated: false,
    })
  })

  it('keeps literal mixed line endings, tabs, punctuation and full-width spaces', () => {
    expect(changes('序章\r\n甲删 乙\r丙\t丁。', '序章\n甲 乙\r\n丙 丁！')).toEqual([
      ['\r\n', '\n'], ['删', ''], ['\r', '\r\n'], ['\t', ' '], ['。', '！'],
    ])
    expect(changes('首 行\r\n\n尾', '首　行\n尾')).toEqual([[' ', '　'], ['\r\n', '']])
    expect(changes('甲\r\n乙\r丙\n\n尾', '甲\n乙\r\n丙\r\n尾\n')).toEqual([
      ['\r\n', '\n'], ['\r', '\r\n'], ['\n\n', '\r\n'], ['', '\n'],
    ])
  })

  it('moves both ends to real grapheme boundaries including changes inside a cluster', () => {
    for (const [x, y] of [
      ['𠮷', '𠮶'], ['e\u0301', 'e\u0300'], ['a', 'a\u0301'], ['é', 'e\u0301'],
      ['👩🏽‍💻', '👩🏻‍💻'], ['👨‍👩‍👧‍👦', '👨‍👩‍👧'], ['✌️', '✌'], ['🇨🇳', '🇨🇦'],
      ['क्‍ष', 'क'], ['\r\n', '\r'], ['\n', '\r\n'],
    ]) {
      const prefix = '甲'.repeat(2047)
      expect(changes(prefix + x + '尾', prefix + y + '尾')).toEqual([[x, y]])
    }
  })

  it('keeps CRLF and attached marks intact among long passages of ordinary and full-width text', () => {
    for (const length of [93, 94, 95, 96, 97, 190, 191, 192, 193, 194]) {
      const gap = '，中！１２\t甲'.repeat(30).slice(0, length)
      const lines = '\r\n'.repeat(length)
      const before = '西' + gap + 'Ａ\u0301北' + lines + '东\r\n尾'
      const after = '南' + gap + 'Ａ\u0308北' + lines + '东\n尾'
      expect(changes(before, after)).toEqual([['西', '南'], ['Ａ\u0301', 'Ａ\u0308'], ['\r\n', '\n']])
    }
  })

  it('distinguishes numeric text, the corresponding character and a complete emoji in repeated prose', () => {
    const gap = '回到十七码头，风向变了。\r\n'
    expect(changes(['A', '65', '7️⃣', '7', '９'].join(gap), ['65', 'A', '7', '7️⃣', '9'].join(gap))).toEqual([
      ['A', '65'], ['65', 'A'], ['7️⃣', '7'], ['7', '7️⃣'], ['９', '9'],
    ])
    for (const [old, replacement] of [['\r\n', '\u{10000}'], ['\u{10000}', '\r\n'], ['\r\n', '\r']]) {
      expect(changes(old + gap + '晴', replacement + gap + '雨')).toEqual([[old, replacement], ['晴', '雨']])
    }
  })

  it('skips large equal passages and distinguishes sparse edits inside repeated paragraphs', () => {
    const same = '第一句\r\n👩‍💻，同一段落。\n'.repeat(20_000)
    const left = same + '旧' + same + '删' + same + '后'
    const right = same + '新' + same + same + '增后'
    expect(changes(left, right)).toEqual([['旧', '新'], ['删', ''], ['', '增']])
  })

  it('distinguishes replacements and insertions inside a run of identical characters', () => {
    const run = '甲'.repeat(4_000)
    for (const old of ['甲', '']) {
      expect(changes(run + old + run + '尾', run + '乙' + run + '末')).toEqual([[old, '乙'], ['尾', '末']])
      expect(changes(run + '乙' + run + '末', run + old + run + '尾')).toEqual([['乙', old], ['末', '尾']])
    }
  })

  it('finds unchanged passages beyond the local alignment window', () => {
    const passage = '一行完全没有更动的正文，仍应留在两处差异之间。'
    const inserted = '新增段落。\r\n'.repeat(230)
    for (const removed of ['', '删'.repeat(1250)]) {
      expect(changes('前' + removed + passage + '甲', '前' + inserted + passage + '乙'))
        .toEqual([[removed, inserted], ['甲', '乙']])
    }
  })

  it('keeps giant clusters and opposite regional-indicator parity together, without an empty tail change', () => {
    const marks = '\u0301'.repeat(20_000)
    const flags = '🇨🇳'.repeat(3_000)
    for (const [a, b] of [['e' + marks, 'a' + marks], [flags, '🇯' + flags]]) {
      expect(changes('前' + a + '尾', '前' + b + '尾')).toEqual([[a, b]])
    }
    expect(changes('甲🇳🇯🇨𠮷末', '乙🇯🇳🇯🇨𠮷末')).toEqual([['甲🇳🇯🇨', '乙🇯🇳🇯🇨']])
  })

  it('retains a common suffix after a mark attached to opposite flag pairs', () => {
    for (const count of [7, 3_000]) {
      const left = '🇨🇳'.repeat(count), right = '🇯' + left
      expect(changes('前🇨🇳' + left, '前🇯🇳' + left)).toEqual([['🇨🇳', '🇯🇳']])
      for (const mark of ['\u0301', '\ufe0f', '\u200d']) {
        const old = left + mark, next = right + mark
        expect(changes('前' + old + '尾声', '前' + next + '尾声')).toEqual([[old, next]])
        expect(changes('前' + next + '尾声', '前' + old + '尾声')).toEqual([[next, old]])
      }
    }
  })

  it('keeps 100 separate edits, then combines the remaining changes without discarding the suffix', () => {
    for (const count of [99, 100, 101, 1000]) {
      const left = '旧甲'.repeat(count) + '尾', right = '新甲'.repeat(count) + '尾'
      const { ranges, truncated } = checked(left, right)
      expect(truncated).toBe(count > 100)
      expect(ranges).toHaveLength(Math.min(100, count))
      expect(ranges[0]).toEqual({ start: 0, end: 1, otherStart: 0, otherEnd: 1 })
      const start = (ranges.length - 1) * 2
      expect(ranges.at(-1)).toEqual({ start, end: count * 2 - 1, otherStart: start, otherEnd: count * 2 - 1 })
    }
  })

  it('bounds completely different 8 MiB texts and keeps the first changed scalar at EOF precise', () => {
    const size = 8 * 1024 * 1024
    const prefix = 'x'.repeat(size - 4)
    expect(findFileDifferences(prefix + '𠮷', prefix + '𠮶').ranges).toEqual([
      { start: size - 4, end: size - 2, otherStart: size - 4, otherEnd: size - 2 },
    ])
    expect(findFileDifferences('a'.repeat(size), 'b'.repeat(size))).toEqual({
      ranges: [{ start: 0, end: size, otherStart: 0, otherEnd: size }], truncated: false,
    })
  })

  it('keeps ambiguous complex text together on a webview without Intl.Segmenter', () => {
    vi.stubGlobal('Intl', Object.create(Intl, { Segmenter: { value: undefined } }))
    try {
      checked('前🇨🇳👩🏿‍💻e\u0301后\r\n乙', '前🇨🇦👩🏿‍💻e\u0300后\n乙')
      expect(changes('原甲旧乙', '改甲新乙')).toEqual([['原', '改'], ['旧', '新']])
    } finally {
      vi.unstubAllGlobals()
    }
  })

  it('keeps each chapter’s own boundaries while revisiting mixed joins in reverse order', () => {
    const cases = ['🇨🇳', 'e\u0301', '👩🏿‍💻', '\r\n', '𠮷']
    const readers = Array.from({ length: 100 }, (_, i) => {
      const glyph = cases[i % cases.length]
      const prefix = '甲'.repeat(i % 7 + 1)
      const edge = fileBoundary(prefix + glyph + '乙')
      expect(edge(prefix.length + 1, false)).toBe(prefix.length)
      return { edge, start: prefix.length, glyph }
    })
    for (const { edge, start, glyph } of readers.reverse()) {
      expect(edge(start + 1, true)).toBe(start + glyph.length)
      expect(edge(start + glyph.length - 1, false)).toBe(start)
    }
  })

  it('round-trips synthetic Unicode edits with unpaired regional indicators, combining marks and CRLF', () => {
    let seed = 0x1234abcd
    const next = (n: number) => {
      seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5
      return (seed >>> 0) % n
    }
    const alphabet = ['甲', '。', '𠮷', '\u0301', 'e', '👩‍💻', '🇨', '🇳', '\u200d', '\r', '\n', '\r\n', '\t', ' ']
    const sample = () => Array.from({ length: next(16) }, () => alphabet[next(alphabet.length)]).join('')
    for (let i = 0; i < 100; i++) {
      const before = sample(), middle = sample(), after = sample()
      checked(before + sample() + middle + sample() + after, before + sample() + middle + sample() + after)
    }
  })
})

describe('shared raw file boundaries', () => {
  const samples = [
    '甲\r\n乙\r丙\n',
    '甲𠮷e\u0301👩🏽‍💻क्‍ष乙',
    '🇦🇧🇨🇩🇪🇫🇬',
    '\u0600🇦🇧🇨🇩🇪🇫\u0301甲🇯🇵🇨🇳️',
    '🇨🇳🇨🇳\r\n🇨🇳🇨🇳🇨🇳🇨🇳\u200d👩',
  ]

  it('matches native grapheme boundaries in both directions, including attached flag runs', () => {
    for (const text of samples) {
      const cut = fileBoundary(text), segments = segmenter.segment(text)
      for (let i = text.length; i >= 0; i--) {
        const glyph = segments.containing(i)
        expect(cut(i, false)).toBe(glyph?.index ?? text.length)
        expect(cut(i, true)).toBe(glyph && glyph.index < i ? glyph.index + glyph.segment.length : i)
      }
    }
  })

  it('rounds conservatively if native segmentation is missing', () => {
    vi.stubGlobal('Intl', Object.create(Intl, { Segmenter: { value: undefined } }))
    try {
      for (const text of samples) {
        const cut = fileBoundary(text), segments = segmenter.segment(text)
        for (let i = 0; i <= text.length; i++) {
          const lo = cut(i, false), hi = cut(i, true)
          expect(lo <= i && i <= hi).toBe(true)
          for (const at of [lo, hi]) {
            expect(segments.containing(at)?.index ?? text.length).toBe(at)
            expect(cut(at, false)).toBe(cut(at, true))
          }
        }
      }
    } finally {
      vi.unstubAllGlobals()
    }
  })

  it('locates 100 edits in one uninterrupted run of over one million flags', () => {
    const gap = '🇨🇳'.repeat(10_484)
    const text = (gap + '🇨🇳').repeat(100)
    const cut = fileBoundary(text)
    const { ranges, truncated } = findFileDifferences(text, (gap + '🇯🇵').repeat(100))
    expect(truncated).toBe(false)
    expect(ranges).toHaveLength(100)
    for (const [i, range] of ranges.entries()) {
      const end = (i + 1) * (gap.length + 4)
      expect(range).toEqual({ start: end - 4, end, otherStart: end - 4, otherEnd: end })
      expect(cut(end - 1, false)).toBe(end - 4)
      expect(cut(end - 3, true)).toBe(end)
    }
  })
})
