import { describe, expect, it } from 'vitest'
import { planFileAdoption, type FileCompareInputs } from './fileAdoption'
import { checkedComparison } from './fileCompareModel'
import { beginReview, keepOriginal, restoreOriginal, reviewList, type FileReview } from './fileCompareReview'
import { fileCompareSource } from './fileCompareSource'
import { findFileDifferences } from './fileDifferences'
import type { Work } from './native'

function compare(texts: string[], text: string): FileCompareInputs {
  const work: Work = {
    id: 'work', documentId: 'doc', title: '渡口', revision: 2, updatedAt: 11, sectioned: true,
    chapters: texts.map((text, i) => ({ id: 'c' + i, title: '同名', text, archived: false, updatedAt: 11 })),
  }
  const source = fileCompareSource(work, work.chapters.map(c => c.id))
  return { source, reference: { text }, ...checkedComparison(findFileDifferences(source.text, text), source.text, text) }
}

function keep(input: FileCompareInputs, review: FileReview, index: number) {
  const { plan, reason } = planFileAdoption(input, index)
  if (!plan) throw Error(reason)
  return keepOriginal(input, { ...review, index }, plan)
}

function again(input: FileCompareInputs, previous: FileReview, offset = 0) {
  return beginReview(input, { offset, kept: Array.from(previous.kept.values()) })
}

describe('keeping individual differences in a read-only review', () => {
  it('advances, wraps, visits kept items in document order and restores one at its real index', () => {
    const input = compare(['甲。乙。丙。丁。'], '一。二。三。四。')
    const first = keep(input, beginReview(input), 3)
    expect(first.index).toBe(0)
    const two = keep(input, first, 1)
    expect(two.index).toBe(2)
    expect(reviewList(input, two)).toEqual([0, 2])
    expect(reviewList(input, { ...two, inspecting: 1 })).toEqual([1, 3])
    expect(first.kept.size).toBe(1)
    const back = restoreOriginal({ ...two, inspecting: 1 })
    expect(back.index).toBe(1)
    expect(back.inspecting).toBeUndefined()
    expect(reviewList(input, back)).toEqual([0, 1, 2])
    expect(input.ranges).toHaveLength(4)
  })

  it('never confuses equal texts with an empty queue, including a final saved adoption', () => {
    const ref = '东岸。船已靠岸。'
    const input = compare(['西岸。船未靠岸。'], ref)
    const left = keep(input, beginReview(input), 0)
    const finished = keep(input, left, 1)
    expect(finished.index).toBe(-1)
    expect(finished.kept.size).toBe(2)
    expect(reviewList(input, finished)).toHaveLength(0)
    const after = again(compare(['西岸。船已靠岸。'], ref), left, 4)
    expect(after.index).toBe(-1)
    expect(after.kept.size).toBe(1)
    const equal = again(compare([ref], ref), finished)
    expect(equal.kept.size).toBe(0)
  })

  it('follows the fixed reference across edits to earlier text, never a repeated replacement in another chapter', () => {
    const ref = '序。海面明亮。海面明亮。'
    const before = compare(['序。海面漆黑。', '海面漆黑。'], ref)
    const last = keep(before, beginReview(before), 1)
    const changed = compare(['另一段很长的序。海面漆黑。', '海面漆黑。'], ref)
    const current = again(changed, last, ref.lastIndexOf('明'))
    expect(current.index).toBe(0)
    expect([...current.kept.keys()]).toEqual([2])
    expect(again(compare(['序。海面漆黑。', '海面昏暗。'], ref), last).kept.size).toBe(0)
    expect(again(compare(['序。海面漆黑。海面漆黑。', ''], ref), last).kept.size).toBe(0)
    expect(again(compare(['序。海面漆黑。海面漆', '黑。'], ref), last).kept.size).toBe(0)
  })

  it.each([['旧',''], ['', '新'], ['\r\n','\n'], ['👩‍🚀','👩‍🔬'], ['e\u0301','o\u0308']])(
    'matches raw spans for %j → %j, including zero-width gaps', (old, replacement) => {
      const ref = '路口。风' + replacement + '向北。'
      const input = compare(['旧的路口。风' + old + '向北。'], ref)
      const saved = keep(input, beginReview(input), 1)
      expect([...again(compare(['路口。风' + old + '向北。'], ref), saved).kept.keys()]).toEqual([0])
      expect(again(compare(['路口。风明向北。'], ref), saved).kept.size).toBe(0)
      expect(again(compare(['路口。风' + old + '向北。'], '路口。风雨向北。'), saved).kept.size).toBe(0)
    })

  it('drops a newly ambiguous chapter gap, even with exactly the same joined text', () => {
    const ref = '风往北。'
    const input = compare(['风北。', ''], ref)
    const saved = keep(input, beginReview(input), 0)
    expect(again(compare(['风', '北。'], ref), saved).kept.size).toBe(0)
  })

  it('does not hide the grouped tail, and keeps decisions bounded to fully displayed fragments', () => {
    const ref = '东。'.repeat(101)
    const text = '西。'.repeat(100) + '东。'
    const input = compare([text], ref)
    const last = keep(input, beginReview(input), 99)
    const grouped = compare(['西。'.repeat(101)], ref)
    expect(grouped.truncated).toBe(true)
    expect(again(grouped, last, 198)).toMatchObject({ index: 99, kept: new Map() })
    const record = JSON.stringify([...last.kept.values()])
    expect(record).not.toContain('西。西。')
    expect(record).not.toContain('同名')
  })
})
