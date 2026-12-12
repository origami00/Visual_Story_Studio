import {
  dialogueLabels, headingText, isDialogue, speakerText, voiceSuffix,
  type Element, type Elements, type Kind,
} from './model'
import { sceneIndex } from './scenes'

export interface ProofRun {
  key: string
  kind: Kind
  text: string
  gap: boolean
  more?: boolean
}

function direction(text: string) {
  return !text.trim() || /^(?:\(.*\)|（.*）)$/s.test(text.trim()) ? text : '（' + text + '）'
}

function cueLabel(line: Element) {
  const type = line.speech?.dialogueType
  const suffix = voiceSuffix(line.kind) || (type === 'voice_over' ? ' (V.O.)' : '')
  const label = type && type !== 'normal' && type !== 'voice_over' ? dialogueLabels[type] : ''
  return suffix + (label ? ' · ' + label : '')
}

// The cue is a display convenience within a continuous speech. Never infer a
// character ID from a name or carry a speaker across a scene or an action.
export function proofRuns(lines: Elements): ProofRun[] {
  const numbers = new Map(sceneIndex(lines).map(s => [s.key, s.number]))
  const runs: ProofRun[] = []
  let cue: { run: ProofRun; id?: string; name: string; label: string; spoken: boolean } | undefined
  for (const [index, line] of lines.entries()) {
    const { key, kind, text, speech } = line
    const add = (kind: Kind, text: string, gap: boolean) => {
      const run = { key, kind, text, gap }
      runs.push(run)
      return run
    }
    if (kind === 'parenthetical') {
      add(kind, direction(text), false)
      continue
    }
    if (!isDialogue(kind) && kind !== 'character_cue') {
      cue = undefined
      if (kind === 'scene_heading') {
        const number = numbers.get(key)
        add(kind, (number ? number + '　' : '') + headingText(line), true)
      } else add(kind, text, true)
      continue
    }

    const name = speakerText(line)
    const anonymous = isDialogue(kind) && speech?.dialogueType === 'anonymous'
    const id = anonymous ? undefined : speech?.characterId
    const label = cueLabel(line)
    if (anonymous && (cue?.name || cue?.id)) cue = undefined
    const changed = cue && ((id && id !== cue.id && (cue.id || !name)) || (name && name !== cue.name))
    if (cue?.spoken && cue.label !== label && !name && !id && !label) cue = undefined
    const needsCue = kind === 'character_cue' || changed || (!cue && (name || id || label)) ||
      (cue?.spoken && label !== cue.label)
    if (needsCue) {
      const display = name || (id ? '未命名人物' : '')
      const suffix = display.endsWith(label) ? '' : display ? label : label.replace(/^[ ·]+/, '')
      const run = add('character_cue', display + suffix, true)
      cue = { run, id, name, label, spoken: false }
    } else if (cue && label && !cue.spoken && cue.label !== label) {
      if (!cue.run.text.endsWith(label)) cue.run.text += label
      cue.label = label
    }
    for (const note of [speech?.delivery, speech?.parenthetical]) {
      if (!note) continue
      const previous = runs.at(-1)
      const following = lines[index + 1]
      const hint = direction(note)
      if (previous?.kind === 'parenthetical' && previous.text === hint) continue
      if (kind === 'character_cue' && following?.kind === 'parenthetical' && direction(following.text) === hint) continue
      add('parenthetical', hint, false)
    }
    if (kind !== 'character_cue') {
      add(kind, text, !cue && runs.at(-1)?.kind !== 'parenthetical')
      if (cue) {
        cue.spoken = true
        cue.id ??= id
      }
    }
  }
  return runs
}

export interface RunMeasure {
  rows: number
  // UTF-16 offset of the first grapheme on a zero-based visual row.
  offsetAt(row: number): number
}

const graphemes = typeof Intl.Segmenter === 'function'
  ? new Intl.Segmenter('zh', { granularity: 'grapheme' })
  : undefined

// Search only at a page seam, not every line of a very long passage.
export function boundaryFinder(text: string) {
  let glyphs: Intl.Segments | undefined
  return (before: (start: number, end: number) => boolean) => {
    let low = 0
    let high = text.length
    while (low < high) {
      const mid = Math.floor((low + high) / 2)
      const glyph = graphemes && (glyphs ??= graphemes.segment(text)).containing(mid)
      let start = glyph?.index ?? mid
      if (!glyph && start > low && ((/[\uDC00-\uDFFF]/.test(text[start]) && /[\uD800-\uDBFF]/.test(text[start - 1])) ||
        (text[start] === '\n' && text[start - 1] === '\r'))) start--
      const end = glyph ? start + glyph.segment.length :
        start + (text.codePointAt(start)! > 0xffff || text.startsWith('\r\n', start) ? 2 : 1)
      if (before(start, end)) low = end
      else high = start
    }
    return low
  }
}

function keepWithNext(current: Kind, next: Kind) {
  if (current === 'scene_heading') return next !== 'scene_heading'
  return (current === 'character_cue' || current === 'parenthetical') &&
    (next === 'parenthetical' || isDialogue(next))
}

// Work in whole baselines. A heading, speaker, directions and speech travel as
// one unit when possible. Only oversize groups need measured text boundaries.
export function proofPages(runs: readonly ProofRun[], metrics: readonly RunMeasure[], capacity = 37) {
  if (!Number.isSafeInteger(capacity) || capacity < 1 || metrics.length !== runs.length ||
    metrics.some(m => !Number.isSafeInteger(m.rows) || m.rows < 1)) {
    throw new RangeError('剧本分页参数无效')
  }
  const pages: ProofRun[][] = [[]]
  let left = capacity
  function turn() {
    pages.push([])
    left = capacity
  }

  for (let start = 0; start < runs.length;) {
    let end = start
    let height = metrics[start].rows
    while (end + 1 < runs.length && keepWithNext(runs[end].kind, runs[end + 1].kind)) {
      end++
      height += Number(runs[end].gap) + metrics[end].rows
    }
    const lead = height > capacity ? height - metrics[end].rows + Math.min(2, metrics[end].rows) : height
    if (left < capacity && lead + Number(runs[start].gap) > left) turn()

    for (let i = start; i <= end; i++) {
      const run = runs[i]
      const layout = metrics[i]
      let row = 0
      let from = 0
      while (row < layout.rows) {
        if (left <= Number(run.gap) && left !== capacity) turn()
        const gap = row === 0 && left !== capacity && run.gap
        left -= Number(gap)
        const remaining = layout.rows - row
        let take = Math.min(left, remaining)
        if (take > 2 && remaining - take === 1) take--
        row += take
        const more = row < layout.rows
        const to = more ? layout.offsetAt(row) : run.text.length
        pages[pages.length - 1].push({ ...run, text: run.text.slice(from, to), gap, more })
        from = to
        left -= take
        if (more) turn()
      }
    }
    start = end + 1
  }
  return pages
}
