import { createHash } from 'node:crypto'
import { describe, expect, it } from 'vitest'
import type { ExportDifference, ExportPreview, ExportRequest, ReviewPage } from './exportApi'
import { differencePosition, differenceRange } from './exportDifference'
import { checkedPage, checkedPreview, verifyCompleteSample } from './exportProof'
import { loadExportOptions, verbatimText } from './exportSettings'

const sha = (body: Buffer | string) => createHash('sha256').update(body).digest('hex')

// Build a synthetic native answer independently from the UTF-16 position we
// expect to highlight, including every possible byte inside a scalar or CRLF.
function fixture(chapters: string[], index: number, start: number, inner = 0, kind: ExportDifference['kind'] = 'changed') {
  const chapter = chapters[index]
  const items = chapters.map((body, i) => ({
    chapterId: 'chapter-' + (chapters.length - i), title: '同名', characters: [...body.replace(/\p{White_Space}/gu, '')].length,
  }))
  const request: ExportRequest = {
    projectId: 'project', workId: 'work', documentId: 'doc', revision: 1, chapterIds: items.map(item => item.chapterId),
    options: verbatimText(loadExportOptions()),
  }
  const pages: string[] = []
  const scalars = [...chapter]
  for (let i = 0; i < scalars.length;) {
    let end = i + 2048
    if (scalars[end - 1] === '\r' && scalars[end] === '\n') end++
    pages.push(scalars.slice(i, end).join(''))
    i = end
  }
  if (!pages.length) pages.push('')
  let page = 1, local = start
  while (page < pages.length && local >= pages[page - 1].length) local -= pages[page++ - 1].length
  const prefix = chapters.slice(0, index).join('')
  const preceding = chapter.slice(0, start)
  const lines = preceding.split(/\r\n?|\n/u)
  const chapterId = items[index].chapterId
  const byteOffset = Buffer.byteLength(prefix + preceding) + inner
  const difference: ExportDifference = {
    kind, byteOffset, chapterId, page, pageStartByte: Buffer.byteLength(prefix + pages.slice(0, page - 1).join('')),
    line: lines.length, column: [...lines.at(-1)!].length + 1,
  }
  const body = chapters.join('')
  const existing = Buffer.from(body)
  if (kind === 'changed') existing[byteOffset] ^= 1
  const existingDigest = sha(kind === 'existingShorter' ? existing.subarray(0, byteOffset)
    : kind === 'existingLonger' ? body + '尾' : existing)
  const sample = [...body].slice(0, 4096).join('')
  const preview: ExportPreview = {
    sample, truncated: sample.length < body.length, items, chapters: chapters.length, group: null, files: ['渡口.txt'],
    sourceHash: sha(JSON.stringify(chapters)), characters: items.reduce((n, item) => n + item.characters, 0),
    verbatim: { bytes: Buffer.byteLength(body), sha256: sha(body) }, existingDigest, conflict: true, difference,
  }
  const review: ReviewPage = { sourceHash: preview.sourceHash, chapterId, order: index + 1, page,
    pages: pages.length, text: pages[page - 1] }
  return { request, preview, review, position: { index, page }, local, difference }
}

function check(value: ReturnType<typeof fixture>, expected: string) {
  const { request, preview, review, position, local } = value
  expect(checkedPreview(preview, request, true)).toBe(preview)
  expect(differencePosition(preview)).toEqual(position)
  expect(checkedPage(review, preview, position)).toBe(review)
  expect(differenceRange(preview, review)).toEqual({ start: local, end: local + expected.length })
  expect(review.text.slice(local, local + expected.length)).toBe(expected)
}

describe('first different byte in the selected TXT', () => {
  it('maps all bytes inside a scalar and both bytes of CRLF to their complete local range', () => {
    const parts = ['\ufeff', '甲', '𠮷', '\r\n', 'e', '\u0301', '\r', '🌙', '\n', '\t', ' ', '乙']
    const body = parts.join('')
    for (const chapters of [[body], ['先\r\n', '', body, '后']]) {
      let start = 0
      for (const part of parts) {
        for (let byte = 0; byte < Buffer.byteLength(part); byte++) {
          for (const kind of ['changed', 'existingShorter'] as const)
            check(fixture(chapters, chapters.indexOf(body), start, byte, kind), part)
        }
        start += part.length
      }
    }
  })

  it('uses chapter-local line breaks even across adjacent chapter CR and LF', () => {
    const chapters = ['甲\r', '\n𠮷', '']
    check(fixture(chapters, 0, 1), '\r')
    check(fixture(chapters, 1, 0), '\n')
    check(fixture(chapters, 1, 1, 2), '𠮷')
  })

  it('keeps CRLF together on the 2048th scalar and handles a truncated sample ending at CR', () => {
    const first = '海'.repeat(2047) + '\r\n'
    const second = '舟'.repeat(2046) + '\r\n'
    const body = first + second + '\ufeff岸'
    check(fixture([body], 0, 2047, 1), '\r\n')
    check(fixture([body], 0, first.length), '舟')
    check(fixture([body], 0, first.length + 2046, 1), '\r\n')
    check(fixture([body], 0, first.length + second.length), '\ufeff')
    const wide = '𠮷'.repeat(2048)
    check(fixture([wide + '甲'], 0, wide.length - 2, 3), '𠮷')
    check(fixture([wide + '甲'], 0, wide.length), '甲')
  })

  it('locates first differences beyond the sample without mistaking earlier chapters for local lines', () => {
    const first = '舟'.repeat(4097)
    const prior = ('甲'.repeat(2047) + '\r\n').repeat(3)
    check(fixture([first, prior + '🌙\n𠮷'], 1, prior.length + 3, 1), '𠮷')
    check(fixture([first, '海'.repeat(6144) + '潮'], 1, 6144), '潮')
    check(fixture([first, '　\t\r\n'], 1, 2, 1), '\r\n')
  })

  it('locates EOF only at the final page of the last chapter, including blank chapters', () => {
    for (const chapters of [[''], ['', ''], ['甲', ''], ['甲', '\r\n'], ['海'.repeat(2048)],
      ['𠮷'.repeat(4096)], ['甲', '海'.repeat(2047) + '\r\n'], ['甲'.repeat(6000), '\r\n末尾']]) {
      check(fixture(chapters, chapters.length - 1, chapters.at(-1)!.length, 0, 'existingLonger'), '')
    }
  })
})

describe('difference evidence', () => {
  it('verifies the real shorter file digest for any known prefix, even partway through a scalar', async () => {
    const full = '𠮷甲'
    const prefix = '甲'.repeat(4096)
    for (const source of [fixture([full], 0, 0, 0, 'existingShorter'), fixture([full], 0, 0, 2, 'existingShorter'),
      fixture([prefix + '海'], 0, 4096, 0, 'existingShorter'), fixture([prefix + '海'], 0, 4, 1, 'existingShorter')]) {
      const { preview, request } = source
      await verifyCompleteSample(checkedPreview(preview, request, true))
      const invalid = { ...preview, existingDigest: sha(source.difference.byteOffset ? '' : '甲') }
      await expect(verifyCompleteSample(checkedPreview(invalid, request, true))).rejects.toThrow(/SHA-256/)
    }
    // The native reader alone can verify a prefix that extends beyond the sample.
    await verifyCompleteSample(fixture([prefix + '海'], 0, 4096, 1, 'existingShorter').preview)
  })

  it('checks the position immediately after the sample, allowing LF after a final CR', () => {
    const body = 'a'.repeat(4096) + 'X'
    const source = fixture([body], 0, 4096)
    check(source, 'X')
    const { preview, difference, request } = source
    const shifted = { ...preview, difference: { ...difference, line: 2, column: 1 } }
    expect(() => checkedPreview(shifted, request, true)).toThrow(/差异/)
    const cr = '甲'.repeat(4095) + '\r'
    check(fixture([cr + '\n海'], 0, 4095, 1), '\r\n')
    check(fixture([cr + '海'], 0, 4096), '海')
    check(fixture([cr, '\n海'], 1, 0), '\n')
  })

  it('rejects a known next chapter even when consecutive headings are identical', () => {
    for (const chapters of [['甲', '乙'], ['引', '甲', '乙']]) {
      const { preview, request, difference } = fixture(chapters, chapters.length - 2, 0)
      const wrong = { ...preview, difference: { ...difference, byteOffset: difference.byteOffset + 4, column: 2 } }
      expect(() => checkedPreview(wrong, request, true)).toThrow(/差异/)
    }
  })

  it('does not attribute whitespace from another known page to its neighboring chapter', () => {
    const chapters = ['A', '   ', 'B']
    const { preview, difference, review, position } = fixture(chapters, 1, 1)
    for (const [index, pageStartByte, column] of [[0, 0, 3], [2, 2, 1]]) {
      const other = fixture(chapters, index, 0)
      const invalid = { ...preview, difference: { ...difference,
        chapterId: other.review.chapterId, pageStartByte, column } }
      expect(checkedPage(review, other.preview, position)).toBe(review)
      expect(differenceRange(invalid, review)).toBeUndefined()
      expect(() => checkedPage(other.review, invalid, other.position)).toThrow()
      expect(() => checkedPage(review, invalid, position)).toThrow()
    }
  })

  it('rejects malformed coordinates, non-scalar page starts, impossible pages and unselected chapters', () => {
    const { request, preview, difference } = fixture(['海\r\n', '𠮷甲'], 1, 2, 1)
    for (const patch of [
      { kind: 'unknown' }, { kind: 'existingLonger' }, { byteOffset: -1 }, { byteOffset: preview.verbatim!.bytes },
      { pageStartByte: difference.pageStartByte + 1 }, { pageStartByte: 0 }, { pageStartByte: difference.byteOffset + 1 },
      { page: 2 }, { chapterId: 'unknown' }, { chapterId: request.chapterIds[0] }, { line: 2 }, { column: 3 },
      ...['page', 'line', 'column', 'byteOffset', 'pageStartByte'].flatMap(key =>
        [-1, 0.5, '1', Number.NaN, Number.MAX_SAFE_INTEGER + 1, null, undefined].map(n => ({ [key]: n }))),
    ]) {
      const invalid = { ...preview, difference: { ...difference, ...patch } } as ExportPreview
      expect(differencePosition(invalid)).toBeUndefined()
      expect(() => checkedPreview(invalid, request, true)).toThrow(/差异/)
    }
  })

  it('rejects a target outside its chapter or one that disagrees with a known sample', () => {
    const { preview, review, position, difference } = fixture(['甲', '乙\r\n海'], 1, 1, 1)
    for (const patch of [{ sourceHash: 'c'.repeat(64) }, { chapterId: 'other' }, { order: 1 },
      { text: '乙\n海' }, { text: '乙\r\n舟' }, { text: '乙\r\n海 ' }, { text: '乙' }, { page: 2 }]) {
      const invalid = { ...review, ...patch }
      expect(differenceRange(preview, invalid)).toBeUndefined()
      expect(() => checkedPage(invalid, preview, position)).toThrow()
    }
    const earlier = { ...review, chapterId: preview.items[0].chapterId, text: '甲', order: 1 }
    expect(differenceRange(preview, earlier)).toBeUndefined()
    expect(checkedPage(earlier, preview, { index: 0, page: 1 })).toBe(earlier)
    const wrongEnd = { ...preview, difference: { ...difference, kind: 'existingLonger' as const, byteOffset: preview.verbatim!.bytes } }
    expect(() => checkedPage(review, wrongEnd, position)).toThrow()
  })

  it('refuses inconsistent target columns and page counts beyond the visible sample', () => {
    const body = '甲'.repeat(6144) + '舟\n𠮷'
    const { preview, review, position, difference } = fixture([body], 0, 6146, 3)
    for (const patch of [{ column: 2 }, { line: 1 }, { byteOffset: preview.verbatim!.bytes }, { pageStartByte: difference.pageStartByte - 1 }]) {
      const bad = { ...preview, difference: { ...difference, ...patch } }
      expect(() => checkedPage(review, bad, position)).toThrow()
      expect(differenceRange(bad, review)).toBeUndefined()
    }
    const other = { ...review, page: 1, text: '甲'.repeat(2048) }
    expect(differenceRange(preview, other)).toBeUndefined()
    expect(checkedPage(other, preview, { index: 0, page: 1 })).toBe(other)
    expect(() => checkedPage({ ...other, pages: 3 }, preview, { index: 0, page: 1 })).toThrow()
  })
})
