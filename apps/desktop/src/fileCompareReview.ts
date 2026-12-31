import type { AdoptionEdit } from './adoptionEdit'
import type { FileCompareInputs } from './fileAdoption'
import { resumeDifference, type FileComparison } from './fileCompareModel'
import { fileSpanLocator } from './fileCompareSource'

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
    ranges.forEach(({ start, end, otherStart, otherEnd }, index) => {
      const choice = previous.get(otherStart)
      if (!choice || (truncated && index === ranges.length - 1) ||
          choice.original.length !== end - start || choice.suggestion.length !== otherEnd - otherStart ||
          !source.text.startsWith(choice.original, start) || !reference.text.startsWith(choice.suggestion, otherStart)) return
      // A gap can now belong to two chapters, or a mark can straddle a seam.
      const { part, seam, crossChapter } = locate(start, end)
      if (!seam && !crossChapter && part.chapter.id === choice.chapterId) kept.set(index, choice)
    })
  }
  const first = point ? resumeDifference(input, point.offset) : 0
  return { index: pendingFrom(ranges.length, kept, first), kept }
}

// Only offered with an existing safe, fully previewed single-change plan.
// Detach the small strings so a slice cannot retain the previous manuscript.
export function keepOriginal({ ranges }: FileComparison, review: FileReview, plan: AdoptionEdit): FileReview {
  const { index } = review
  const kept = new Map(review.kept)
  kept.set(index, {
    offset: ranges[index].otherStart, chapterId: plan.target.chapter.id,
    original: Array.from(plan.removed).join(''), suggestion: Array.from(plan.inserted).join(''),
  })
  return { index: pendingFrom(ranges.length, kept, index + 1), kept }
}

export function restoreOriginal(review: FileReview): FileReview {
  if (review.inspecting === undefined) return review
  const kept = new Map(review.kept)
  kept.delete(review.inspecting)
  return { index: review.inspecting, kept }
}
