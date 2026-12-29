import type { WorkReplacementTarget, WorkSearchCount, WorkSearchHit } from './workSearch'

// A missing chapter means none. Keep only the choices that depart from the
// chapter's default, so "all but one" is cheap even in a very long chapter.
interface Choice { all: boolean; exceptions: ReadonlySet<number> }
export type WorkSelection = ReadonlyMap<string, Choice>
type Hit = Pick<WorkSearchHit, 'chapterId' | 'ordinal'>
const whole: Choice = { all: true, exceptions: new Set() }

export function isSelected(selection: WorkSelection, id: string, ordinal: number) {
  const choice = selection.get(id)
  return !!choice && choice.all !== choice.exceptions.has(ordinal)
}

export function selectedInChapter(selection: WorkSelection, id: string, total: number) {
  const choice = selection.get(id)
  if (!choice) return 0
  return choice.all ? total - choice.exceptions.size : choice.exceptions.size
}

export function selectChapters(selection: WorkSelection, ids: string[], checked: boolean): WorkSelection {
  const next = new Map(selection)
  for (const id of ids) {
    if (checked) next.set(id, whole)
    else next.delete(id)
  }
  return next
}

export function selectHits(selection: WorkSelection, hits: readonly Hit[], checked: boolean): WorkSelection {
  const next = new Map(selection)
  const changed = new Map<string, Set<number>>()
  for (const { chapterId, ordinal } of hits) {
    const prior = selection.get(chapterId)
    const all = prior?.all ?? false
    let exceptions = changed.get(chapterId)
    if (!exceptions) {
      exceptions = new Set(prior?.exceptions)
      changed.set(chapterId, exceptions)
      next.set(chapterId, { all, exceptions })
    }
    if (checked === all) exceptions.delete(ordinal)
    else exceptions.add(ordinal)
  }
  return next
}

function invalid(): never {
  throw new Error('所选命中与预览不符，请重新查找。')
}

// Stable chapter order and sorted ordinals also bind an IPC retry to the
// exact reviewed subset. A wholly selected chapter retains the old wire shape.
export function replacementTargets(count: WorkSearchCount, selection: WorkSelection) {
  const targets: WorkReplacementTarget[] = []
  for (const { chapterId, count: total } of count.chapters) {
    const choice = selection.get(chapterId)
    if (!choice) continue
    const ordinals = [...choice.exceptions].sort((a, b) => a - b)
    if (ordinals.some(i => !Number.isSafeInteger(i) || i < 1 || i > total)) invalid()
    const selected = selectedInChapter(selection, chapterId, total)
    if (!selected) continue
    const target: WorkReplacementTarget = { chapterId, count: selected }
    if (selected !== total) {
      target.selection = { mode: choice.all ? 'exclude' : 'include', total, ordinals }
    }
    targets.push(target)
  }
  return targets
}

/** Recheck a requested review page against the worker's authoritative counts. */
export function readSelection(count: WorkSearchCount, targets: readonly WorkReplacementTarget[]): WorkSelection {
  const selected = new Map<string, Choice>()
  let index = 0
  for (const { chapterId, count: total } of count.chapters) {
    const target = targets[index]
    if (!target) break
    if (target.chapterId !== chapterId) continue
    index++
    const subset = target.selection
    if (subset === undefined) {
      if (target.count !== total) invalid()
      selected.set(chapterId, whole)
      continue
    }
    if (!subset || subset.total !== total || !Number.isSafeInteger(target.count) ||
        target.count <= 0 || target.count >= total || !['include', 'exclude'].includes(subset.mode)) invalid()
    const { mode, ordinals } = subset
    const all = mode === 'exclude'
    if (!Array.isArray(ordinals) || ordinals.length !== (all ? total - target.count : target.count) ||
        ordinals.some((n, i) => !Number.isSafeInteger(n) || n < 1 || n > total || i > 0 && n <= ordinals[i - 1])) invalid()
    selected.set(chapterId, { all, exceptions: new Set(ordinals) })
  }
  if (index !== targets.length) invalid()
  return selected
}
