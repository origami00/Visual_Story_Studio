import { describe, expect, it } from 'vitest'
import type { ExportFolder, ExportPreview, ExportRequest, ExportResult, ReviewPage } from './exportApi'
import { checkedFolder, checkedPage, checkedPreview, checkedReceipt, reviewCatalog } from './exportProof'
import { loadExportOptions, verbatimText } from './exportSettings'

const request: ExportRequest = {
  projectId: 'p', workId: 'w', documentId: 'd', revision: 5, chapterIds: ['c', 'a'],
  options: { ...loadExportOptions(), split: true, format: 'txt' },
}
const preview: ExportPreview = {
  files: ['001-港口.txt', '002-港口.txt'], group: '潮声', sample: '港口\n\n海面', truncated: true,
  sourceHash: 'b'.repeat(64), chapters: 2, characters: 2, conflict: false, existingDigest: null,
  items: [{ chapterId: 'c', title: '港口', characters: 2 }, { chapterId: 'a', title: '港口', characters: 0 }],
}
const page: ReviewPage = { order: 1, sourceHash: preview.sourceHash, chapterId: 'c', page: 3, pages: 3, text: '尾句。' }
const folder: ExportFolder = { path: '\\\\?\\D:\\交付', token: '00000000-0000-4000-a000-000000000001' }
const result: ExportResult = {
  jobId: 'job', sourceHash: preview.sourceHash, count: 2, path: 'D:\\交付\\潮声', recoveryPath: null, bytes: 30,
}

describe('one-file verbatim TXT', () => {
  const once = { ...request, options: verbatimText(request.options) }
  const plan = (sample: string, characters: number, truncated = false): ExportPreview => ({
    ...preview, files: ['潮声.txt'], group: null, sample, characters, truncated,
    items: [{ ...preview.items[0], characters }, preview.items[1]],
  })
  const check = (source: ExportPreview, bytes: number, req: ExportRequest = once) =>
    checkedReceipt({ ...result, count: 1, path: result.path + '.txt', bytes }, 'job', folder, source, req)

  it('accepts an empty file for several empty chapters without weakening newline-only or replacement checks', () => {
    const empty = checkedPreview(plan('', 0), once, false)
    expect(check(empty, 0).bytes).toBe(0)
    expect(() => check(empty, 1)).toThrow(/回执/)
    expect(() => check({ ...empty, conflict: true, existingDigest: 'a'.repeat(64) }, 0)).toThrow(/回执/)
    expect(() => check(empty, 0, { ...once, options: { ...once.options, separation: 'none' } })).toThrow(/回执/)
    const whitespace = checkedPreview(plan('\t \r\n\u0085　', 0), once, false)
    expect(() => check(whitespace, 0)).toThrow(/回执/)
    expect(check(whitespace, 9).bytes).toBe(9)
  })

  it('excludes even 2000 long duplicate chapter headings from the verbatim sample budget', () => {
    const chapterIds = Array.from({ length: 2000 }, (_, i) => String(i))
    const req = { ...once, chapterIds }
    const title = '𠮷'.repeat(100)
    const items = chapterIds.map(chapterId => ({ chapterId, title, characters: 0 }))
    const source = checkedPreview({ ...plan('', 0), chapters: items.length, items }, req, false)
    expect(check(source, 0, req).bytes).toBe(0)
    expect(() => checkedPreview({ ...source, items: [...items].reverse() }, req, false)).toThrow()
  })

  it('rejects any conflicting option in both previews and receipts, including nonempty files', () => {
    const source = plan('甲', 1)
    for (const patch of [
      { format: 'markdown' }, { format: 'pdf' }, { split: true }, { includeWork: true }, { includeChapter: true },
      { indent: true }, { lineEnding: 'lf' }, { lineEnding: 'crlf' }, { bom: true }, { bom: undefined },
    ] as const) {
      const invalid = { ...once, options: { ...once.options, ...patch } } as ExportRequest
      expect(() => checkedPreview(source, invalid, false)).toThrow()
      expect(() => check(source, 3, invalid)).toThrow(/回执/)
    }
  })

  it('measures complete literal text including form feed, page labels and the original leading U+FEFF', () => {
    const source = checkedPreview(plan('\ufeff甲𠮷\r\n\f—— 分页 ——', 9), once, false)
    const bytes = new TextEncoder().encode(source.sample).length
    expect(check(source, bytes).bytes).toBe(bytes)
    for (const bad of [0, bytes - 1, bytes + 1, bytes + 3]) expect(() => check(source, bad)).toThrow(/回执/)
  })

  it('checks the 4096-scalar prefix and requires bytes for the unseen remainder', () => {
    const sample = '𠮷'.repeat(4096)
    const complete = checkedPreview(plan(sample, 4096), once, false)
    const bytes = sample.length * 2
    expect(check(complete, bytes).bytes).toBe(bytes)
    for (const bad of [plan('', 0, true), plan('甲', 0), plan('\ud800', 1), plan(sample + ' ', 4096),
      plan(sample, 4095, true), plan(sample, 4097), plan(sample.slice(2), 4096, true)]) {
      expect(() => checkedPreview(bad, once, false)).toThrow()
      expect(() => check(bad, bytes)).toThrow(/回执/)
    }
    const tail = checkedPreview(plan(sample, 4098, true), once, false)
    expect(() => check(tail, bytes + 1)).toThrow(/回执/)
    expect(check(tail, bytes + 2).bytes).toBe(bytes + 2)
    const spaces = checkedPreview(plan(sample, 4096, true), once, false)
    expect(() => check(spaces, bytes)).toThrow(/回执/)
    expect(check(spaces, bytes + 1).bytes).toBe(bytes + 1)
  })
})

describe('saved export plan and review', () => {
  it('maps duplicate headings and empty chapters to original and output order', () => {
    const catalog = reviewCatalog(checkedPreview(preview, request, false), ['a', 'b', 'c'].map(id =>
      ({ id, title: '组稿标签', text: '', archived: id === 'b', updatedAt: 1 })))
    expect(catalog.rows.map(row => [row.original, row.title, row.file])).toEqual([
      [2, '港口', '001-港口.txt'], [1, '港口', '002-港口.txt'],
    ])
    expect(catalog.duplicates).toEqual(catalog.rows)
    expect(catalog.empty).toEqual([catalog.rows[1]])
  })

  it('rejects partial, swapped, unbound or malformed manifests', () => {
    for (const patch of [{ files: [] }, { files: [...preview.files].reverse() }, { items: [...preview.items].reverse() },
      { items: [] }, { items: [{ ...preview.items[0], characters: -1 }, preview.items[1]] }, { characters: 12 },
      { sourceHash: '' }, { group: '..' }, { group: null }, { conflict: true }, { existingDigest: 'a'.repeat(64) },
      { files: ['001-..\\x.txt', preview.files[1]] }, { files: ['001-港口.exe', preview.files[1]] }])
      expect(() => checkedPreview({ ...preview, ...patch }, request, false)).toThrow()
  })

  it('matches async pages to the native source, order, chapter and requested edge', () => {
    const tail = { index: 0, page: null }
    expect(checkedPage(page, preview, tail)).toBe(page)
    for (const patch of [{ sourceHash: 'a'.repeat(64) }, { chapterId: 'a' }, { order: 2 }, { pages: 4 },
      { page: 0 }, { page: 2 }, { text: '' }, { text: '𠮷'.repeat(2050) }])
      expect(() => checkedPage({ ...page, ...patch }, preview, tail)).toThrow()
    expect(() => checkedPage(page, preview, { ...tail, page: 1 })).toThrow()
  })

  it('accepts only complete 2048-scalar windows, extending once across a CRLF boundary', () => {
    const position = { index: 0, page: 1 }
    const check = (text: string, pages = 2) => checkedPage({ ...page, page: 1, pages, text }, preview, position)
    const full = '𠮷'.repeat(2048)
    const joined = '𠮷'.repeat(2047) + '\r\n'
    expect(check(full).text).toBe(full)
    expect(check(joined).text).toBe(joined)
    expect(check(joined, 1).text).toBe(joined)
    for (const invalid of ['缺段', '𠮷'.repeat(2047), full + '甲', full + '\n', '文'.repeat(2047) + '\uD801'])
      expect(() => check(invalid)).toThrow(/核对片段/)
    expect(() => check('字', 1)).toThrow(/核对片段/)
    expect(() => checkedPage({ ...page, chapterId: 'a', order: 2, text: '' }, preview, { index: 1, page: null })).toThrow()
    expect(checkedPage({ ...page, chapterId: 'a', order: 2, page: 1, pages: 1, text: '' },
      preview, { index: 1, page: 1 }).text).toBe('')
  })

  it('requires the actual job, source, count, path, byte count and backup path to agree', () => {
    expect(checkedFolder(folder)).toBe(folder)
    expect(() => checkedFolder({ ...folder, path: 'D:\\交付\\..\\别处' })).toThrow()
    expect(() => checkedFolder({ ...folder, token: '' })).toThrow()
    const verify = (value: ExportResult) => checkedReceipt(value, 'job', folder, preview, request)
    expect(verify(result)).toBe(result)
    for (const patch of [{ jobId: 'other' }, { sourceHash: 'c'.repeat(64) }, { count: 1 },
      { path: 'D:\\交付\\其他' }, { path: 'D:\\交付\\潮声\\001-港口.txt' }, { bytes: -1 },
      { bytes: 0 }, { bytes: Number.MAX_SAFE_INTEGER + 1 }, { recoveryPath: 'D:\\交付\\其他.bak' }])
      expect(() => verify({ ...result, ...patch })).toThrow(/回执/)
  })

  it('allows valid zero byte TXT delivery, requires a recovery file only on replacement', () => {
    const plain = { ...request, chapterIds: ['a'], options: { ...request.options, split: false, includeWork: false, includeChapter: false } }
    const plan = { ...preview, files: ['空章.txt'], chapters: 1, characters: 0, items: [preview.items[1]], group: null, sample: '' }
    const empty = { ...result, count: 1, path: 'D:\\交付\\空章.txt', bytes: 0 }
    expect(checkedReceipt(empty, 'job', folder, plan, plain)).toBe(empty)
    const replaced = { ...plan, conflict: true, existingDigest: 'a'.repeat(64) }
    const check = (recoveryPath: string | null) =>
      checkedReceipt({ ...empty, recoveryPath }, 'job', folder, replaced, plain)
    const file = '.vss-export-recovery-' + 'f'.repeat(32) + '.bak'
    expect(check('D:\\交付\\' + file).count).toBe(1)
    for (const wrong of [null, 'D:\\别处\\' + file, 'D:\\交付\\unknown.bak', 'D:\\交付\\' + file + '\\'])
      expect(() => check(wrong)).toThrow()
    expect(() => checkedReceipt({ ...empty, path: empty.path + '/' }, 'job', folder, plan, plain)).toThrow()
  })

  it('binds complete TXT and Markdown receipts to UTF-8, preserving BOM, CRLF and supplementary characters', () => {
    for (const format of ['txt', 'markdown'] as const) {
      const sample = format === 'txt' ? '甲𠮷\r\n' : '```\r\n甲𠮷\r\n\r\n```'
      const file = '潮声.' + (format === 'txt' ? 'txt' : 'md')
      const plan = { ...preview, group: null, files: [file], truncated: false, sample, chapters: 1, items: [preview.items[0]] }
      const req = { ...request, chapterIds: ['c'], options: { ...request.options, split: false, format, bom: format === 'txt',
        includeChapter: false, includeWork: false, lineEnding: 'crlf' as const } }
      const check = (bytes: number) => checkedReceipt({ ...result, count: 1, path: 'D:\\交付\\' + file, bytes },
        'job', folder, plan, req)
      const size = new TextEncoder().encode(sample).length + (req.options.bom ? 3 : 0)
      expect(check(size).bytes).toBe(size)
      for (const bad of [1, sample.length, size - 1, size + 1]) expect(() => check(bad)).toThrow(/回执/)
    }
  })

  it('uses only defensible size bounds when the display text cannot determine the output bytes', () => {
    const plain = { ...request, options: { ...request.options, split: false } }
    const one = { ...preview, files: ['潮声.txt'], group: null, truncated: false, sample: '海—— 分页 ——潮' }
    const ack = { ...result, count: 1, path: result.path + '.txt' }
    for (const source of ['海\f潮', one.sample]) {
      const bytes = new TextEncoder().encode(source).length
      expect(checkedReceipt({ ...ack, bytes }, 'job', folder, one, plain).bytes).toBe(bytes)
    }
    const cut = { ...one, sample: '开头', truncated: true }
    expect(checkedReceipt({ ...ack, bytes: 30000 }, 'job', folder, cut, plain).bytes).toBe(30000)
    expect(() => checkedReceipt({ ...ack, bytes: 1 }, 'job', folder, cut, plain)).toThrow(/回执/)
    const withBOM = { ...request, options: { ...request.options, bom: true } }
    expect(() => checkedReceipt({ ...result, bytes: 7 }, 'job', folder, preview, withBOM)).toThrow(/回执/)
    expect(checkedReceipt(result, 'job', folder, preview, withBOM)).toBe(result)
    for (const format of ['docx', 'html', 'epub', 'pdf'] as const) {
      const req = { ...plain, options: { ...plain.options, format } }
      const plan = { ...one, files: ['潮声.' + format], sample: '海'.repeat(5000), characters: 5000 }
      const value = { ...ack, bytes: 2048, path: result.path + '.' + format }
      expect(checkedReceipt(value, 'job', folder, plan, req)).toBe(value)
    }
  })
})
