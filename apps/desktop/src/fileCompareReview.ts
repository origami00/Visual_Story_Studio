import type { AdoptionEdit } from './adoptionEdit'
import { keptChoiceVerifier, type FileCompareInputs } from './fileAdoption'
import { resumeDifference, type FileComparison } from './fileCompareModel'
import { fileSpanLocator } from './fileCompareSource'
import { differenceLimits } from './fileDifferences'

// Only the reference position is stable between reviews. No saved chapter,
// write plan or index from the previous diff travels back to the editor.
interface KeptOriginal {
  offset: number
  chapterId: string
  original: string
  suggestion: string
}

export interface ReviewPoint {
  offset: number
  kept: KeptOriginal[]
  limit?: number
}

export interface FileReview {
  // Both cursors are indices in the complete, checked result. -1 means no
  // pending changes. Looking through kept differences preserves our place.
  index: number
  inspecting?: number
  kept: ReadonlyMap<number, KeptOriginal>
  // An earlier edit can push a choice into the grouped tail. These do
  // not count as kept and cannot hide any part of an unverified group.
  unlisted?: KeptOriginal[]
}

export function reviewFull({ kept, unlisted }: FileReview) {
  return kept.size + (unlisted?.length ?? 0) >= differenceLimits.at(-1)!
}

export function reviewChoices({ kept, unlisted }: FileReview) {
  return [...kept.values(), ...(unlisted ?? [])]
}

export function reviewList({ ranges }: FileComparison, review: FileReview) {
  const kept = review.inspecting !== undefined
  return ranges.flatMap((_, i) => review.kept.has(i) === kept ? [i] : [])
}

function pendingFrom(count: number, kept: FileReview['kept'], start: number) {
  for (let i = 0; i < count; i++) {
    const index = (start + i) % count
    if (!kept.has(index)) return index
  }
  return -1
}

// Ranges have already passed checkedComparison, including all unchanged
// gaps. Reconcile only short choices without rebuilding edit plans
// (which would read long chapter prefixes for every mark).
export function beginReview(input: FileCompareInputs, point?: ReviewPoint): FileReview {
  const { source, reference, ranges, truncated } = input
  const kept = new Map<number, KeptOriginal>()
  if (point?.kept.length) {
    const previous = new Map(point.kept.map(choice => [choice.offset, choice]))
    const locate = fileSpanLocator(source)
    const safe = keptChoiceVerifier(source)
    ranges.forEach(({ start, end, otherStart, otherEnd }, index) => {
      const choice = previous.get(otherStart)
      if (!choice || (truncated && index === ranges.length - 1) ||
          choice.original.length !== end - start || choice.suggestion.length !== otherEnd - otherStart ||
          !source.text.startsWith(choice.original, start) || !reference.text.startsWith(choice.suggestion, otherStart)) return
      // A gap can now belong to two chapters, or a mark can straddle a seam.
      const { part, seam, crossChapter } = locate(start, end)
      if (!seam && !crossChapter && part.chapter.id === choice.chapterId &&
          safe(part, start, end, choice.suggestion)) kept.set(index, choice)
    })
  }
  const first = point ? resumeDifference(input, point.offset) : 0
  const review: FileReview = { index: pendingFrom(ranges.length, kept, first), kept }
  if (truncated && point?.kept.length) {
    const { otherStart, otherEnd } = ranges.at(-1)!
    const unlisted = point.kept.filter(choice => choice.offset >= otherStart &&
      choice.offset + choice.suggestion.length <= otherEnd)
    if (unlisted.length) review.unlisted = unlisted
  }
  return review
}

// checkedExpansion has verified the preceding rows and the new tail. Keep
// the current cursor unless the individual row under it is now confirmed.
export function expandReview(input: FileCompareInputs, previous: FileReview): FileReview {
  if (!previous.unlisted?.length) return previous
  const offset = input.ranges[previous.index].otherStart
  const review = beginReview(input, { offset, kept: reviewChoices(previous) })
  if (previous.inspecting !== undefined && review.kept.has(previous.inspecting)) {
    review.inspecting = previous.inspecting
  }
  return review
}

// Only offered with an existing safe, fully previewed single-change plan.
// Detach the small strings so a slice cannot retain the previous manuscript.
export function keepOriginal({ ranges }: FileComparison, review: FileReview, plan: AdoptionEdit): FileReview {
  if (reviewFull(review)) return review
  const { index } = review
  const kept = new Map(review.kept)
  kept.set(index, {
    offset: ranges[index].otherStart, chapterId: plan.target.chapter.id,
    original: Array.from(plan.removed).join(''), suggestion: Array.from(plan.inserted).join(''),
  })
  return { ...review, index: pendingFrom(ranges.length, kept, index + 1), kept }
}

export function restoreOriginal(review: FileReview): FileReview {
  if (review.inspecting === undefined) return review
  const kept = new Map(review.kept)
  kept.delete(review.inspecting)
  return { ...review, inspecting: undefined, index: review.inspecting, kept }
}
