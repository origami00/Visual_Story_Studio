import { expect, it } from 'vitest'
import { fileCompareLocation, fileCompareSource, fileSpanLocator, verifyFileCompare } from './fileCompareSource'
import type { Project, Work } from './native'

function manuscript(...texts: string[]): Work {
  return {
    id: 'work', title: '远山', documentId: 'main', revision: 3, sectioned: true, updatedAt: 10,
    chapters: texts.map((text, i) => ({ id: 'c' + i, title: '同名章', text, archived: false, updatedAt: 10 })),
  }
}
const snapshot = (...texts: string[]) => fileCompareSource(manuscript(...texts), texts.map((_, i) => 'c' + i))

it('matches all possible owners when walking spans across empty chapters in either direction', () => {
  for (const chapters of [[''], ['', '', ''], ['', 'A', '', 'B', ''], ['AB', 'C', '', '', 'DE']]) {
    const source = snapshot(...chapters)
    const locate = fileSpanLocator(source)
    for (let i = 0; i <= source.text.length; i++) {
      for (const start of [i, source.text.length - i]) {
        for (let end = start; end <= source.text.length; end++) {
          const owners = source.parts.filter(p => p.offset <= start && end <= p.offset + p.chapter.text.length)
          const result = locate(start, end)
          expect(result.crossChapter).toBe(owners.length === 0)
          expect(result.seam).toBe(owners.length > 1)
          if (owners.length) expect(result.part).toBe(owners.at(-1))
        }
      }
    }
  }
})

it('keeps the selected order and a raw snapshot, including repeated passages, whitespace and empty chapters', () => {
  const work = manuscript(' 空格\t\r', '', '\n𠮷', ' 空格\t\r', '不选')
  const ids = ['c3', 'c1', 'c2', 'c0']
  const source = fileCompareSource(work, ids)
  ids.reverse()
  work.chapters[3].text = '后来修改'
  expect(source.chapterIds).toEqual(['c3', 'c1', 'c2', 'c0'])
  expect(source.text).toBe(' 空格\t\r\n𠮷 空格\t\r')
  expect(source.bytes).toBe(Buffer.byteLength(source.text))
  expect(fileCompareLocation(source, 0, 1).target.chapter).toMatchObject({ id: 'c3', text: ' 空格\t\r' })
  const last = source.text.lastIndexOf('空格')
  expect(fileCompareLocation(source, last, last + 2).target.chapter.id).toBe('c0')
})

it('rejects ambiguous, missing or archived chapters and malformed Unicode before joining', () => {
  const work = manuscript('甲', '乙', '\ud800', '\udc00')
  work.chapters[1].archived = true
  for (const ids of [[], ['c0', 'c0'], ['c1'], ['c4'], ['c2', 'c3']])
    expect(() => fileCompareSource(work, ids)).toThrow()
  work.chapters[1].id = 'c0'
  expect(() => fileCompareSource(work, ['c0'])).toThrow()
})

it('charges UTF-8 bytes across only the selected chapters, including the exact 8 MiB boundary', () => {
  const limit = 8 * 1024 * 1024
  const work = manuscript('x'.repeat(limit - 7), '海𠮷', 'a', '海𠮷。')
  const source = fileCompareSource(work, ['c1', 'c0'])
  expect(source.bytes).toBe(limit)
  const last = source.text.length - 1
  expect(fileCompareLocation(source, last, last + 1)).toMatchObject({
    target: { chapter: { id: 'c0' }, start: limit - 8, end: limit - 7 }, line: 1, column: limit - 7,
  })
  for (const ids of [['c0', 'c1', 'c2'], ['c0', 'c3']])
    expect(() => fileCompareSource(work, ids)).toThrow(/8 MiB.*缩小选章/)
})

it('maps raw UTF-16 ranges to LF offsets but reports one-based scalar columns', () => {
  const raw = '序\r\n甲𠮷e\u0301👩‍💻\r乙\n丙\r\n终'
  const source = snapshot('题', raw)
  const locate = (start: number, end = start) => fileCompareLocation(source, start + 1, end + 1)
  expect(locate(6, 19)).toMatchObject({
    target: { chapter: { id: 'c1', text: raw }, start: 5, end: 17 }, line: 2, column: 3, crossChapter: false,
  })
  expect(locate(1, 3)).toMatchObject({ target: { start: 1, end: 2 }, line: 1, column: 2 })
  expect(locate(13, 14)).toMatchObject({ target: { start: 12, end: 13 }, line: 2, column: 8 })
  expect(locate(15, 16)).toMatchObject({ target: { start: 14, end: 15 }, line: 3, column: 2 })
  expect(locate(raw.length)).toMatchObject({ target: { start: 18, end: 18 }, line: 5, column: 2 })
  for (const split of [2, 5, 7, 9, 10, 11, 12, 18]) {
    expect(() => locate(split)).toThrow(/组合字符或换行/)
    expect(() => locate(0, split)).toThrow(/组合字符或换行/)
  }
  for (const [start, end] of [[-1, 0], [2, 1], [0.5, 1], [0, NaN], [0, Infinity], [0, 22]])
    expect(() => fileCompareLocation(source, start, end)).toThrow()
})

it('treats end as exclusive, skips empty seams, and anchors EOF to the last selected chapter', () => {
  const first = '前\r\n👩‍💻和'
  const source = snapshot('', first, '', '', '后', '')
  const edge = first.length
  expect(fileCompareLocation(source, 0, 0).target.chapter.id).toBe('c1')
  expect(fileCompareLocation(source, 3, edge)).toMatchObject({
    target: { chapter: { id: 'c1' }, start: 2, end: 8 }, crossChapter: false,
  })
  expect(fileCompareLocation(source, 3, edge + 1)).toMatchObject({
    target: { chapter: { id: 'c1' }, start: 2, end: 7 }, line: 2, column: 1, crossChapter: true,
  })
  for (const end of [edge, edge + 1])
    expect(fileCompareLocation(source, edge, end)).toMatchObject({
      target: { chapter: { id: 'c4' }, start: 0, end: end - edge }, crossChapter: false,
    })
  expect(fileCompareLocation(source, edge + 1, edge + 1)).toMatchObject({
    target: { chapter: { id: 'c5' }, start: 0, end: 0 }, line: 1, column: 1, crossChapter: false,
  })
  const empty = snapshot(...Array<string>(2_000).fill(''))
  expect(empty.bytes).toBe(0)
  expect(fileCompareLocation(empty, 0, 0).target.chapter.id).toBe('c1999')
})

it('checks CR/LF and regional indicator boundaries inside the actual editing chapters', () => {
  const source = snapshot('甲\r', '\n乙')
  expect(fileCompareLocation(source, 1, 3)).toMatchObject({
    target: { chapter: { id: 'c0' }, start: 1, end: 2 }, crossChapter: true,
  })
  expect(fileCompareLocation(source, 2, 3)).toMatchObject({
    target: { chapter: { id: 'c1' }, start: 0, end: 1 }, line: 1, column: 1, crossChapter: false,
  })
  const flags = snapshot('🇨', '🇳🇺')
  expect(() => fileCompareLocation(flags, 0, 4)).toThrow(/组合字符/)
  expect(() => fileCompareLocation(flags, 4, 6)).toThrow(/组合字符/)
})

it('requires an exact active saved manuscript, including unselected chapters, without relying on client timestamps', () => {
  const work = manuscript('甲\r\n', '乙', '归档')
  work.chapters[2].archived = true
  const sibling = { ...manuscript('同作品副稿'), documentId: 'other' }
  const project: Project = {
    id: 'p', title: '合成项目', path: '/synthetic', works: [work, sibling], drafts: [], creativeDrafts: [],
    scripts: [], manuscriptDocuments: [work, sibling].map(w =>
      ({ documentId: w.documentId, workId: w.id, title: '正文', kind: 'novel' })),
  }
  const verify = (fresh: Project) => verifyFileCompare(project, work, 'c0', fresh)
  const ok = structuredClone(project)
  ok.works[0].updatedAt++
  ok.works[0].chapters[0].updatedAt++
  ok.works.reverse()
  expect(() => verify(ok)).not.toThrow()
  expect(() => verifyFileCompare({ ...project, works: [sibling] }, work, 'c0', ok)).toThrow()
  expect(() => verifyFileCompare({ ...project, works: [work, work] }, work, 'c0', ok)).toThrow()
  for (const id of ['missing', 'c2']) expect(() => verifyFileCompare(project, work, id, ok)).toThrow()
  const changes: ((p: Project) => unknown)[] = [
    p => p.id += '1', p => p.path += '/copy', p => p.title += '副本',
    p => delete p.drafts, p => delete p.creativeDrafts, p => Object.assign(p, { drafts: {} }),
    p => Object.assign(p, { drafts: [{}] }), p => Object.assign(p, { creativeDrafts: [{}] }),
    p => delete p.scripts, p => delete p.manuscriptDocuments, p => p.manuscriptDocuments!.shift(),
    p => p.manuscriptDocuments![0].workId = 'other', p => p.manuscriptDocuments!.push(p.manuscriptDocuments![0]),
    p => p.scripts!.push({ ...p.manuscriptDocuments![0], kind: 'screenplay' }),
    p => p.works.shift(), p => p.works.push(p.works[0]), p => p.works[0].id = 'other',
    p => p.works[0].revision++, p => p.works[0].title += '副本', p => p.works[0].sectioned = false,
    p => p.works[0].chapters[0].text = '甲\n', p => p.works[0].chapters[0].archived = true,
    p => p.works[0].chapters[1].text = '改稿', p => p.works[0].chapters[2].title = '其他章名',
    p => p.works[0].chapters.reverse(), p => p.works[0].chapters.pop(),
  ]
  for (const change of changes) {
    const fresh = structuredClone(project)
    change(fresh)
    expect(() => verify(fresh), String(change)).toThrow(/已保存的文稿/)
  }
})
