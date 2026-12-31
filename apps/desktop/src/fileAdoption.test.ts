import { describe, expect, it, vi } from 'vitest'
import { planFileAdoption, planFileRewrite, type FileCompareInputs } from './fileAdoption'
import { prepareAdoption, reverseAdoption } from './adoptionEdit'
import { fileCompareSource } from './fileCompareSource'
import { findFileDifferences } from './fileDifferences'
import { editorText } from './lineEndings'
import { sourceLimit } from './manuscriptImport/split'
import type { Work } from './native'

function compare(texts: string[], text: string, order = texts.map((_, i) => i)): FileCompareInputs {
  const work: Work = {
    id: 'work', documentId: 'doc', title: '檐雨', revision: 3, updatedAt: 10, sectioned: true,
    chapters: texts.map((text, i) => ({ id: 'c' + i, title: '同名章', text, archived: false, updatedAt: 10 })),
  }
  const source = fileCompareSource(work, order.map(i => 'c' + i))
  return { source, reference: { text }, ...findFileDifferences(source.text, text) }
}

function edit(input: FileCompareInputs, index = 0) {
  const { plan, reason } = planFileAdoption(input, index)
  if (!plan) throw Error(reason)
  const { target, rawStart, removed, inserted } = plan
  const raw = target.chapter.text, end = rawStart + removed.length
  expect(raw.slice(rawStart, end)).toBe(removed)
  expect(target.start).toBe(editorText(raw.slice(0, rawStart)).length)
  expect(target.end).toBe(editorText(raw.slice(0, end)).length)
  return { ...plan, next: raw.slice(0, rawStart) + inserted + raw.slice(end) }
}

function refuse(input: FileCompareInputs, index = 0) {
  const result = planFileAdoption(input, index)
  expect(result.plan).toBeUndefined()
  expect(result.reason).toMatch(/\p{Script=Han}/u)
  expect(result.reason).not.toContain('稿件密文')
}

describe('one confirmed external change', () => {
  it('uses selected order and exact offsets, preserving earlier edits and every untouched line ending', () => {
    const old = '甲\r\n𠮷\r乙\n甲\r\n𠮷\r乙\n丙'
    const next = '甲\r\n𠮷\r乙\n甲\r\n𠮷\r新\n丙'
    const input = compare([old, '跳过', '旧序\r\n'], '新序\r\n' + next, [2, 0])
    const copy = structuredClone(input)
    expect(edit(input, 1)).toMatchObject({
      next, target: { chapter: { id: 'c0' } }, rawStart: old.lastIndexOf('乙'), removed: '乙', inserted: '新',
    })
    expect(input).toEqual(copy)
    expect(edit(input).next).toBe('新序\r\n')
  })

  it.each([
    ['', '首句'], ['首句', ''], ['开头', '先开头'], ['结尾', '结尾。'], ['首尾', '首中尾'], ['首中尾', '首尾'],
    ['甲\r\n乙', '甲\n乙'], ['甲\r乙', '甲\r\n乙'], ['\r\n\t', '\r\n　'],
    ['雨👩🏽‍🚀声', '雨👩🏻‍🚀声'], ['e\u0301', 'e\u0300'], ['🇨🇳', '🇨🇦'], ['𠮷', '吉'],
  ])('splices a whole change %j → %j', (a, b) => {
    expect(edit(compare([a], b)).next).toBe(b)
  })

  it('allows an exact chapter ending, but never guesses which side owns an insertion at a seam', () => {
    expect(edit(compare(['甲', '乙'], '改乙')).next).toBe('改')
    expect(edit(compare(['甲', '乙'], '甲改')).next).toBe('改')
    expect(edit(compare(['甲', '乙'], '甲乙尾')).next).toBe('乙尾')
    expect(edit(compare(['甲', '乙'], '首甲乙')).next).toBe('首甲')
    for (const chapters of [['甲', '乙'], ['甲', '', '乙'], ['', '甲乙'], ['甲乙', ''], ['', '']])
      refuse(compare(chapters, chapters[0] + '新' + chapters.slice(1).join('')))
    refuse(compare(['甲', '', '乙'], '丙'))
    refuse(compare(['甲\r', '\n乙'], '甲\n乙'))
  })

  it('checks both the original and resulting chapter even if the joined text has valid flag boundaries', () => {
    refuse(compare(['🇦', '🇧🇨'], '🇦🇧界'))
    refuse(compare(['🇦', '🇧界'], '🇦🇧🇨'))
    expect(edit(compare(['🇦', '🇧界'], '🇦🇧桥')).next).toBe('🇧桥')
  })

  it('requires both marked spans to fit, including one giant grapheme', () => {
    const exact = '𠮷'.repeat(72), over = 'e' + '\u0301'.repeat(144)
    expect(edit(compare([exact], '新')).removed).toBe(exact)
    expect(edit(compare(['旧'], exact)).inserted).toBe(exact)
    for (const text of [exact + '余', over]) {
      refuse(compare([text], ''))
      refuse(compare([''], text))
    }
  })

  it('blocks only the collapsed 100th span, and keeps an ordinary 100th change available', () => {
    const exact = compare(['甲。'.repeat(100)], '乙。'.repeat(100))
    expect(edit(exact, 99).rawStart).toBe(198)
    const many = compare(['甲。'.repeat(102)], '乙。'.repeat(102))
    expect(edit(many, 98).rawStart).toBe(196)
    refuse(many, 99)
  })

  it('charges only this replacement to the selected UTF-8 total, including the exact 8 MiB boundary', () => {
    const pad = 'a'.repeat(sourceLimit - 4)
    const input = compare(['x' + pad + '尾'], '新' + pad)
    refuse(input)
    expect(edit(input, 1).removed).toBe('尾')
    expect(edit(compare(['x' + pad + '尾'], 'x' + pad + '新')).rawStart).toBe(sourceLimit - 3)
  })
})

describe('rejected adoption plans', () => {
  it('only offers plain, verified cuts without grapheme segmentation', () => {
    vi.stubGlobal('Intl', {})
    try {
      refuse(compare(['前👨‍🚀后'], '前👩‍🚀后'))
      refuse(compare(['前e\u0301后'], '前e\u0300后'))
      refuse(compare(['旗🇦'], '旗🇧'))
      expect(edit(compare(['前旧后'], '前新后')).next).toBe('前新后')
      expect(edit(compare(['甲\r乙'], '甲\r\n乙')).next).toBe('甲\r\n乙')
      expect(edit(compare(['ab'], 'a\tb')).next).toBe('a\tb')
    } finally { vi.unstubAllGlobals() }
  })

  it('rejects malformed or unverified local ranges, split characters and whole padded passages', () => {
    const input = compare(['稿件密文前旧后'], '稿件密文前新后')
    for (const index of [-1, 1, 0.5, NaN, Infinity]) refuse(input, index)
    refuse(compare(['相同'], '相同'))
    const only = { start: 0, end: 1, otherStart: 0, otherEnd: 1 }
    for (const bad of [{ start: -1 }, { end: 1.5 }, { otherStart: NaN }, { otherEnd: 2 },
      { otherStart: 1, otherEnd: 0 }, { end: 0, otherEnd: 0 }])
      refuse({ ...compare(['旧'], '新'), ranges: [{ ...only, ...bad }] })
    for (const [a, b] of [['𠮷', '吉'], ['\r\n', '\n'], ['e\u0301', 'a']]) {
      refuse({ ...compare([a], b), ranges: [only] })
      refuse({ ...compare([b], a), ranges: [only] })
    }
    for (const [a, b] of [['旧前', '新前'], ['前旧', '前新'], ['甲中乙', '丙中丁']])
      refuse({ ...compare([a], b), ranges: [{ ...only, end: a.length, otherEnd: b.length }] })
  })

  it('rejects unsafe control characters, stale parts and a mismatched selection without echoing text', () => {
    for (const text of ['\x00', '\x1b', '\x7f', '\u0085', '\uffff', '\ud800', '\u202e', '\u2066']) {
      refuse(compare(['旧'], text))
      if (text !== '\ud800') refuse(compare([text], '新'))
    }
    for (const change of [
      (s: FileCompareInputs['source']) => { s.parts[0].chapter.text = '稿件密文' },
      (s: FileCompareInputs['source']) => { s.parts[0].chapter.archived = true },
      (s: FileCompareInputs['source']) => { s.parts[0].offset = 1 },
      (s: FileCompareInputs['source']) => { s.parts[1].offset-- },
      (s: FileCompareInputs['source']) => { s.parts[1].chapter.id = s.chapterIds[1] = 'c0' },
      (s: FileCompareInputs['source']) => { s.chapterIds.reverse() },
      (s: FileCompareInputs['source']) => { s.bytes = NaN },
    ]) {
      const input = compare(['稿件密文旧', '结'], '稿件密文新结')
      change(input.source)
      refuse(input)
    }
  })

  it('refuses a different reference cut, overlap or missing adjacent change even at valid boundaries', () => {
    const input = compare(['甲中乙'], '丙中丁')
    const [a, b] = input.ranges
    refuse({ ...input, ranges: [{ ...a, otherStart: 2, otherEnd: 3 }, b] })
    refuse({ ...input, ranges: [a, { ...b, start: 0, end: 1 }] }, 1)
    refuse({ ...input, ranges: [a] })
    refuse({ ...input, ranges: [b] })
    refuse({ ...input, ranges: [a, b, b] }, 1)
  })

  it('does not split attachments just outside the visible marks when checking a short replacement', () => {
    for (const [p, s] of [['\u0600', ''], ['\u{110bd}', ''], ['', '\u0301'], ['', '🏽']]) {
      const cut = { start: p.length, end: p.length + 1, otherStart: p.length, otherEnd: p.length + 1 }
      refuse({ ...compare([p + '甲' + s], p + '乙' + s), ranges: [cut] })
    }
  })

  it('targets the full character after a long flag run in a later chapter', () => {
    const flags = '🇨🇦'.repeat(10_000)
    const input = compare(['序', flags + '甲', '终'], '序' + flags + '乙终')
    expect(edit(input)).toMatchObject({
      target: { chapter: { id: 'c1' }, start: flags.length, end: flags.length + 1 },
      rawStart: flags.length, removed: '甲', inserted: '乙',
    })
  })
})

describe('rewriting a single displayed difference', () => {
  it('keeps the checked span even if a new phrase shares part of the old wording', () => {
    const first = '旧船在港。\r\n𠮷\r灯下有旧船。'
    const input = compare([first, '在雨里。\n'], '在雨里。\n旧船在港。\r\n𠮷\r灯下有渡轮。', [1, 0])
    const copy = structuredClone(input)
    const rewrite = planFileRewrite(input, 0, '旧船上的灯').plan!
    expect(rewrite).toMatchObject({ removed: '旧船', inserted: '旧船上的灯', rawStart: first.lastIndexOf('旧'), rewrite: true })
    const work: Work = {
      id: 'w', documentId: 'doc', title: '檐雨', revision: 3, updatedAt: 10, sectioned: true,
      chapters: input.source.parts.map(p => p.chapter).reverse(),
    }
    const saved = prepareAdoption(work, rewrite)!
    expect(saved.work.chapters.map(c => c.text)).toEqual(['旧船在港。\r\n𠮷\r灯下有旧船上的灯。', '在雨里。\n'])
    expect(saved.target.start).toBe(editorText(first).lastIndexOf('旧'))
    expect(saved.step).toMatchObject({ kind: 'undo', rewrite: true })
    const undo = reverseAdoption(saved.work, saved.step)!
    expect(undo.work).toEqual(work)
    expect(undo.step).toMatchObject({ kind: 'redo', rewrite: true })
    expect(reverseAdoption(undo.work, undo.step)).toEqual(saved)
    expect(input).toEqual(copy)
  })

  it.each([
    ['下雨。', '下着雨。', '过一场'], ['还未天亮', '天亮', '天刚刚'],
    ['雨。', '雪。', '👩‍🚀'], ['甲乙', '甲雨乙', '\t '],
    ['甲\r\n乙', '甲\n乙', '\r'], ['甲红乙', '甲蓝乙', '　'],
    ['甲红乙', '甲蓝乙', '蓝'], ['甲红乙', '甲蓝乙', '𠮷'.repeat(72)],
  ])('accepts the complete raw proposal inside %j', (old, external, wording) => {
    const input = compare([old], external)
    const checked = planFileAdoption(input, 0).plan!
    expect(checked).toBeDefined()
    expect(planFileRewrite(input, 0, wording).plan).toEqual({ ...checked, inserted: wording, rewrite: true })
  })

  it('rejects unchanged or empty text, unsupported controls and overlong drafts without quoting them', () => {
    const input = compare(['甲红乙'], '甲蓝乙')
    for (const draft of ['', '红', '密文\u202e', '密文\x00', '密文\u2068', '密文\u0085', '\ud800', '\ufffe',
      '字'.repeat(145), '𠮷'.repeat(72) + '字', 'e' + '\u0301'.repeat(144)]) {
      const proposal = planFileRewrite(input, 0, draft)
      expect(proposal.plan).toBeUndefined()
      expect(proposal.reason).not.toContain('密文')
    }
    expect(planFileRewrite(compare(['甲乙'], '甲雨乙'), 0, '').plan).toBeUndefined()
  })

  it.each([
    [['甲\r', '红乙'], '甲\r蓝乙', '\n'], [['甲红', '\n乙'], '甲蓝\n乙', '\r'],
    [['a', '红乙'], 'a蓝乙', '\u0301'], [['甲红', '乙'], '甲蓝乙', '\u0600'],
    [['🇦红乙'], '🇦蓝乙', '🇧'], [['甲红👩'], '甲蓝👩', '👩‍'],
  ] as const)('checks both chapter and joined boundaries for %j', (texts, external, draft) => {
    const input = compare([...texts], external)
    expect(planFileAdoption(input, 0).plan).toBeDefined()
    expect(planFileRewrite(input, 0, draft).plan).toBeUndefined()
  })

  it('checks the full selected byte budget including chapters not being edited', () => {
    const first = 'a'.repeat(sourceLimit - 4)
    const input = compare([first, 'X'], first + 'Y')
    expect(planFileRewrite(input, 0, '𠮷').plan?.inserted).toBe('𠮷')
    expect(planFileRewrite(input, 0, '𠮷!').reason).toContain('8 MiB')
  })

  it('never upgrades a manual-only or missing difference to an editable target', () => {
    for (const input of [
      compare(['灯', '塔'], '灯在塔'), compare(['灯', '塔'], '海上'), compare(['雨'], '风'.repeat(145)),
      compare(['甲'.repeat(145)], '乙'), compare(['甲'], '乙\u2067'), compare(['无'], '无'),
    ]) expect(planFileRewrite(input, 0, '安全').plan).toBeUndefined()
    const many = compare(['甲。'.repeat(101)], '乙。'.repeat(101))
    for (const index of [-1, 99, Infinity, 100]) expect(planFileRewrite(many, index, '丙').plan).toBeUndefined()
  })

  it('retains conservative behavior without an available grapheme segmenter', () => {
    vi.stubGlobal('Intl', {})
    try {
      const input = compare(['甲红乙'], '甲蓝乙')
      expect(planFileRewrite(input, 0, '绿').plan).toBeDefined()
      expect(planFileRewrite(input, 0, '👩‍🚀').plan).toBeUndefined()
    } finally { vi.unstubAllGlobals() }
  })
})
