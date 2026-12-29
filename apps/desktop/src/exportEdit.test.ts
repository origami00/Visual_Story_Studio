import { createHash } from 'node:crypto'
import { describe, expect, it } from 'vitest'
import type { ExportDifference, ExportPreview, ExportRequest, ReviewPage } from './exportApi'
import { exportEditLocation } from './exportEdit'
import { loadExportOptions, verbatimText } from './exportSettings'
import { editorText, pasteEditorText } from './lineEndings'
import { isCaretBoundary } from './lineLocation'
import type { Work } from './native'

const hash = (text: string | Buffer) => createHash('sha256').update(text).digest('hex')

// Supply the native evidence for the byte within the scalar at a known raw
// offset. The same-titled chapters are deliberately exported in reverse order.
function plan(parts: string[], index: number, offset: number, inner = 0, kind: ExportDifference['kind'] = 'changed') {
  const selected = parts.map((text, i) => ({ id: 'id-' + i, title: '回航', text, archived: false, updatedAt: 1 }))
  const target = selected[index]
  const work: Work = {
    id: 'work', documentId: 'document', title: '海岸', sectioned: true, revision: 3, updatedAt: 1,
    chapters: [{ ...target, id: 'unselected' }, ...selected.slice().reverse()],
  }
  const request: ExportRequest = {
    projectId: 'project', workId: work.id, documentId: work.documentId, revision: work.revision,
    chapterIds: selected.map(chapter => chapter.id), options: verbatimText(loadExportOptions()),
  }
  const scalars = [...target.text]
  const pages: string[] = []
  for (let i = 0; i < scalars.length;) {
    let end = i + 2048
    if (scalars[end - 1] === '\r' && scalars[end] === '\n') end++
    pages.push(scalars.slice(i, end).join(''))
    i = end
  }
  if (!pages.length) pages.push('')
  let at = 0, pageIndex = 0
  while (pageIndex < pages.length - 1 && offset >= at + pages[pageIndex].length) at += pages[pageIndex++].length
  const lines = editorText(target.text.slice(0, offset)).split('\n')
  const bytesBefore = Buffer.byteLength(parts.slice(0, index).join(''))
  const byteOffset = bytesBefore + Buffer.byteLength(target.text.slice(0, offset)) + inner
  const difference: ExportDifference = {
    kind, chapterId: target.id, byteOffset, page: pageIndex + 1,
    pageStartByte: bytesBefore + Buffer.byteLength(target.text.slice(0, at)),
    line: lines.length, column: [...lines.at(-1)!].length + 1,
  }
  const body = parts.join('')
  const old = Buffer.from(body)
  if (kind === 'changed') old[byteOffset] ^= 1
  const existingDigest = hash(kind === 'changed' ? old
    : kind === 'existingShorter' ? old.subarray(0, byteOffset) : body + '尾')
  const items = selected.map(({ id, title, text }) =>
    ({ chapterId: id, title, characters: [...text.replace(/\p{White_Space}/gu, '')].length }))
  const sample = [...body].slice(0, 4096).join('')
  const preview: ExportPreview = {
    files: ['原稿.txt'], group: null, sample, truncated: sample.length < body.length, sourceHash: hash(JSON.stringify(parts)),
    chapters: parts.length, items, characters: items.reduce((n, item) => n + item.characters, 0), conflict: true,
    verbatim: { bytes: Buffer.byteLength(body), sha256: hash(body) }, existingDigest, difference,
  }
  const page: ReviewPage = {
    chapterId: target.id, sourceHash: preview.sourceHash, order: index + 1, page: pageIndex + 1,
    pages: pages.length, text: pages[pageIndex],
  }
  return { work, request, preview, page, difference, target }
}

type Example = ReturnType<typeof plan>
const locate = ({ work, request, preview, page }: Example) => exportEditLocation(work, request, preview, page)

function check(value: Example, start: number, expected: string) {
  const { chapter, start: from, end } = locate(value)
  expect(chapter).toBe(value.target)
  expect([from, end]).toEqual([start, start + expected.length])
  const text = editorText(chapter.text)
  expect(text.slice(from, end)).toBe(expected)
  expect(isCaretBoundary(text, from) && isCaretBoundary(text, end)).toBe(true)
}

describe('edit the first difference in the saved manuscript', () => {
  it('uses the selected ID and exact LF offset, including both bytes of CRLF and repeated passages', () => {
    const prefix = '𠮷\r\n\r\n甲\r甲\n甲'
    const text = prefix + '\r\n乙'
    for (const inner of [0, 1]) {
      const source = plan(['首\r\n', '', text, text], 2, prefix.length, inner)
      check(source, editorText(prefix).length, '\n')
      const { start, end } = locate(source)
      expect(pasteEditorText(text, start, end, '改')).toBe(prefix + '改乙')
    }
    check(plan(['甲\r', '\n乙'], 1, 0), 0, '\n')
    check(plan(['甲\r', '\n乙'], 0, 1), 1, '\n')
    check(plan(['\ufeff𠮷\r\n尾'], 0, 1, 3, 'existingShorter'), 1, '𠮷')
  })

  it('extends to the whole grapheme on either side of a review page boundary', () => {
    const prefix = '海\r\n' + '舟'.repeat(2044)
    for (const glyph of ['e\u0301', '👩🏽‍💻', '👨‍👩‍👧‍👦', '🇨🇳', '❤️', 'क्‍ष']) {
      let at = prefix.length
      for (const scalar of glyph) {
        const source = plan(['先', prefix + glyph + '后'], 1, at, Buffer.byteLength(scalar) - 1)
        check(source, prefix.length - 1, glyph)
        const { chapter, start, end } = locate(source)
        expect(pasteEditorText(chapter.text, start, end, '新')).toBe(prefix + '新后')
        at += scalar.length
      }
    }
  })

  it('counts a CRLF straddling scalar 2048 once, including after the 4096-scalar sample', () => {
    const part = '𠮷'.repeat(2047) + '\r\n'
    const text = part.repeat(3) + '回\r航'
    check(plan([text], 0, 3 * part.length - 2, 1), 3 * (part.length - 1) - 1, '\n')
    check(plan([text], 0, 3 * part.length + 2, 2), 3 * (part.length - 1) + 2, '航')
    const huge = 'e' + '\u0301'.repeat(20000)
    check(plan([huge], 0, 17555, 1), 0, huge)
  })

  it('positions a caret at EOF, even in a final empty chapter or on an exact page boundary', () => {
    for (const text of ['', ' ', '\r\n', '𠮷'.repeat(2048), '甲'.repeat(6144) + '\r\n末尾']) {
      const source = plan(['甲\r', '', text], 2, text.length, 0, 'existingLonger')
      check(source, editorText(text).length, '')
    }
    check(plan(['', ''], 1, 0, 0, 'existingLonger'), 0, '')
  })

  it('distinguishes manuscript whitespace from literal BOM and preserves their raw positions', () => {
    const spaces = '\t\v\f \u0085\u00a0\u1680\u2000\u2028\u2029\u202f\u205f\u3000'
    check(plan(['\ufeff', spaces, '尾'], 1, spaces.length - 1, 2), spaces.length - 1, '　')
    check(plan([spaces, '\ufeff甲'], 1, 0, 2), 0, '\ufeff')
  })
})

describe('saved chapter identity and difference evidence', () => {
  it('refuses assemblies, stale documents, duplicate IDs, archived chapters and altered preview evidence', () => {
    const changes: ((x: Example) => unknown)[] = [
      x => x.request.assemblySourceHash = 'a'.repeat(64),
      x => x.request.assemblySourceHash = '',
      x => x.request.projectId = '',
      x => x.work.id = 'other',
      x => x.work.documentId = 'other',
      x => x.work.revision++,
      x => x.request.options.bom = true,
      x => x.request.options.separation = 'none',
      x => x.request.chapterIds.reverse(),
      x => { x.request.chapterIds[2] = x.request.chapterIds[0]; x.preview.items[2] = x.preview.items[0] },
      x => x.work.chapters.push({ ...x.target }),
      x => x.work.chapters.splice(x.work.chapters.indexOf(x.target), 1),
      x => x.target.archived = true,
      x => x.work.chapters.at(-1)!.archived = true,
      x => x.target.title = '新章名',
      x => x.preview.difference = undefined,
      x => x.preview.existingDigest = x.preview.verbatim!.sha256,
      x => x.preview.sample = x.preview.sample.replace('引', '换'),
      x => x.page.sourceHash = 'c'.repeat(64),
      x => x.page.order = 1,
      x => x.page.chapterId = 'unselected',
      x => x.difference.byteOffset = -1,
      x => x.difference.line++,
      x => x.difference.column++,
    ]
    for (const change of changes) {
      const source = plan(['引', '甲\r\n乙', '尾'], 1, 3, 2)
      change(source)
      expect(() => locate(source), change.toString()).toThrow(/核对|预览|组稿/u)
    }
  })

  it('checks the actual page, raw byte start, total page count and line beyond the preview sample', () => {
    const changes: ((x: Example) => unknown)[] = [
      x => x.page.text = x.page.text.replace('岸', '港'),
      x => x.target.text = x.target.text.replace('岸', '港'),
      x => x.target.text = x.target.text.replace('北\r', '北\n'),
      x => x.work.chapters[1].text = '\ud800',
      x => x.difference.line++,
      x => x.page.pages++,
      x => { x.difference.byteOffset++; x.difference.pageStartByte++ },
      x => x.preview.verbatim!.bytes++,
      x => x.work.chapters.at(-1)!.text += ' ',
      x => x.work.chapters[1].text += ' ',
    ]
    for (const change of changes) {
      const prefix = '𠮷\r\n'.repeat(2200)
      const source = plan(['首', prefix + '北\r岸', ' '.repeat(6000)], 1, prefix.length + 2, 1)
      change(source)
      expect(() => locate(source), change.toString()).toThrow(/核对|预览/u)
    }
  })
})
