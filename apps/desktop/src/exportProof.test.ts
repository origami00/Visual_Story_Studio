import { describe, expect, it } from 'vitest'
import type { ExportFolder, ExportPreview, ExportRequest, ExportResult, ReviewPage } from './exportApi'
import { checkedFolder, checkedPage, checkedPreview, checkedReceipt, reviewCatalog } from './exportProof'
import { loadExportOptions } from './exportSettings'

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
    for (const wrong of [null, 'D:\\别处\\' + file, 'D:\\交付\\unknown.bak']) expect(() => check(wrong)).toThrow()
  })
})
