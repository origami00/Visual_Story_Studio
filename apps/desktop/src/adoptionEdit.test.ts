import { expect, it } from 'vitest'
import { prepareAdoption, reverseAdoption, type AdoptionEdit } from './adoptionEdit'
import { Autosave } from './autosave'
import { editorText } from './lineEndings'
import type { Work } from './native'

function sample(text: string, removed: string, inserted: string, rawStart = text.indexOf(removed)) {
  const work: Work = {
    id: 'work', title: '潮痕', documentId: 'novel', sectioned: true, revision: 1, updatedAt: 1,
    chapters: ['另一个同名章', text].map((body, index) => ({
      id: 'c' + index, title: '回声', text: body, updatedAt: 1, archived: false,
    })),
  }
  const start = editorText(text.slice(0, rawStart)).length
  const edit: AdoptionEdit = {
    target: { chapter: { ...work.chapters[1] }, start, end: start + editorText(removed).length },
    rawStart, removed, inserted,
  }
  return { work, edit }
}

it('edits only the selected raw occurrence and leaves the input snapshots untouched', () => {
  const { work, edit } = sample('甲\r\n𠮷旧\r旧\r\n乙', '旧', '新👩‍💻', 7)
  const original = structuredClone({ work, edit })
  const adopted = prepareAdoption(work, edit)!
  expect({ work, edit }).toEqual(original)
  expect(adopted.target).toMatchObject({
    chapter: { id: 'c1', text: '甲\r\n𠮷旧\r新👩‍💻\r\n乙' }, start: 6, end: 12,
  })
  expect(adopted.step).toEqual({
    kind: 'undo', chapterId: 'c1', rawStart: 7, start: 6, removed: '新👩‍💻', inserted: '旧',
  })
  expect(adopted.work.chapters[0]).toBe(work.chapters[0])
  expect(adopted.work.chapters[1]).toBe(adopted.target.chapter)
  expect(adopted.work.revision).toBe(work.revision)
})

it('round trips insertion, deletion, emoji, repeated breaks and LF-equivalent changes across save receipts', () => {
  for (const [prefix, removed, inserted, suffix] of [
    ['', '', '新', ''], ['', '全删', '', ''], ['甲\r\n', '', '𠮷', '尾'], ['甲\r\n', '', '行末', ''],
    ['甲\r\n', '🇨🇳', '', '尾'], ['甲\r\n', 'e\u0301', '👨‍👩‍👧‍👦', '行'],
    ['甲\r\n', '\r\n', '\n', '\r\n末'], ['\r\n', '\n', '\r\n', '\r'], ['序', '\r', '\n', '尾'],
    ['\r', '\t', '\r\n\t\n', '\n'],
  ]) {
    const { work, edit } = sample(prefix + removed + suffix, removed, inserted, prefix.length)
    const adopted = prepareAdoption(work, edit)!
    expect(adopted.target.chapter.text).toBe(prefix + inserted + suffix)
    expect(adopted.target.start).toBe(edit.target.start)
    expect(adopted.target.end).toBe(edit.target.start + editorText(inserted).length)
    const saved = { ...adopted.work, revision: 2, updatedAt: 2 }
    const undone = reverseAdoption(saved, adopted.step)!
    expect(undone.work).toEqual({ ...work, revision: 2, updatedAt: 2 })
    expect(undone.target).toEqual(edit.target)
    expect(undone.step.kind).toBe('redo')
    const redone = reverseAdoption(undone.work, undone.step)!
    expect(redone.work).toEqual(saved)
    expect(redone.target).toEqual(adopted.target)
    expect(redone.step).toEqual(adopted.step)
  }
})

it('refuses stale, ambiguous or altered targets before applying a patch', () => {
  const { work, edit } = sample('序\r\n原句', '原', '替')
  const here = edit.target
  for (const change of [
    { ...edit, rawStart: 1 }, { ...edit, rawStart: 3.5 }, { ...edit, rawStart: NaN },
    { ...edit, rawStart: -1 }, { ...edit, rawStart: Infinity }, { ...edit, rawStart: 6, removed: '' },
    { ...edit, removed: '句' }, { ...edit, inserted: '原' },
    { ...edit, target: { ...here, start: 3 } }, { ...edit, target: { ...here, end: 4 } },
    ...[{ title: '旧章' }, { id: 'c0' }, { text: '序\n原句' }, { archived: true }].map(delta =>
      ({ ...edit, target: { ...here, chapter: { ...here.chapter, ...delta } } })),
  ]) expect(prepareAdoption(work, change)).toBeUndefined()
  const chapter = work.chapters[1]
  for (const chapters of [[], [chapter, chapter], [{ ...chapter, archived: true }], [{ ...chapter, text: '新稿' }]])
    expect(prepareAdoption({ ...work, chapters }, edit)).toBeUndefined()
  const adopted = prepareAdoption(work, edit)!
  expect(reverseAdoption(work, adopted.step)).toBeUndefined()
})

it('rejects partial characters, CRLF seams, new grapheme joins and unpreviewed input', () => {
  for (const [text, removed, inserted, at] of [
    ['👩‍💻', '👩', '她', 0], ['e\u0301', '\u0301', '', 1], ['🇨🇳', '🇨', '国', 0],
    ['甲\r\n乙', '\r', '。', 1], ['甲\r\n乙', '', '。', 2], ['甲\r\n乙', '\n', '', 2],
    ['甲\r文\n末', '文', '', 2], ['e末', '', '\u0301', 1], ['🇨末', '末', '🇳', 2],
    ['甲', '甲', 'x'.repeat(145), 0], ['x'.repeat(145), 'x'.repeat(145), '甲', 0],
    ...['\u0000', '\u000b', '\uffff', '\ud800', '\udc00'].map(s => ['旧', '旧', s, 0] as const),
  ] as const) {
    const { work, edit } = sample(text, removed, inserted, at)
    expect(prepareAdoption(work, edit)).toBeUndefined()
  }
})

it('uses the post-edit UTF-8 byte count at the comparison limit', () => {
  const { work, edit } = sample('甲' + 'x'.repeat(8 * 1024 * 1024 - 3), '甲', '乙')
  expect(prepareAdoption(work, edit)).toBeDefined()
  expect(prepareAdoption(work, { ...edit, inserted: '𠮷' })).toBeUndefined()
})

it('folds only complete CRLF pairs in long mixed prefixes, including the final pair', () => {
  const prefix = '甲\r\n乙\r丙\n'.repeat(32_000) + '\r\n'
  const { work, edit } = sample(prefix + '印\r\n', '印', '字\r\n句')
  const adopted = prepareAdoption(work, edit)!
  expect(adopted.target.start).toBe(192_001)
  expect(adopted.target.end).toBe(192_004)
  expect(reverseAdoption(adopted.work, adopted.step)!.target).toEqual(edit.target)
  expect(prepareAdoption(work, { ...edit, target: { ...edit.target, start: 192_002, end: 192_003 } })).toBeUndefined()
})

it('can undo before an idle save and retry the same exact draft after a rejected save', async () => {
  const { work, edit } = sample('序\r\n甲\r\n尾', '\r\n', '\n', 4)
  const adopted = prepareAdoption(work, edit)!
  const undone = reverseAdoption(adopted.work, adopted.step)!
  const writes: string[] = []
  const saver = new Autosave(edit.target.chapter.text, work.revision, async (text, revision) => {
    writes.push(text)
    if (writes.length === 1) throw new Error('PROJECT_BUSY')
    return revision + 1
  }, () => {}, async () => false)
  try {
    saver.change(adopted.target.chapter.text)
    saver.change(undone.target.chapter.text)
    expect(await saver.flush()).toBe(true)
    expect(writes).toEqual([])
    saver.change(reverseAdoption(undone.work, undone.step)!.target.chapter.text)
    expect(await saver.flush()).toBe(false)
    expect(saver.state.status).toBe('error')
    expect(await saver.flush()).toBe(true)
    expect(writes).toEqual(['序\r\n甲\n尾', '序\r\n甲\n尾'])
    expect(saver.state).toEqual({ status: 'clean', revision: 2 })
  } finally { saver.dispose() }
})
