import { hasSpeaker, headingText, speakerText, type Elements } from './model'

export interface SceneRange {
  key: string
  number: string
  title: string
  start: number
  end: number // Exclusive. Includes every element up to the next scene heading.
  preamble: boolean
  manual: boolean
  duplicate: boolean
  readOnly: boolean
  speakers: { name: string; key: string }[]
}

// Folding is for lookup only. Neither the script nor its display names are normalized.
function fold(text: string) {
  return text.normalize('NFKC').trim().toLowerCase()
}

export function sceneIndex(lines: Elements): SceneRange[] {
  const result: SceneRange[] = []
  const numbers = new Map<string, SceneRange>()
  let ordinal = 0
  for (let start = 0; start < lines.length;) {
    const first = lines[start]
    const preamble = first.kind !== 'scene_heading'
    const override = preamble ? '' : first.scene?.number?.trim() || ''
    if (!preamble) ordinal++
    const scene: SceneRange = {
      key: first.key, start, end: start, preamble,
      number: preamble ? '' : override || String(ordinal),
      title: preamble ? '场前段落' : headingText(first).trim() || '未命名场景',
      manual: !!override, duplicate: false, readOnly: false, speakers: [],
    }
    if (!preamble) {
      const id = fold(scene.number)
      const previous = numbers.get(id)
      if (previous) previous.duplicate = scene.duplicate = true
      else numbers.set(id, scene)
    }
    // Names are navigation labels. A match never binds a character identity.
    const names = new Set<string>()
    do {
      const line = lines[scene.end++]
      if (line.readOnly) scene.readOnly = true
      if (!hasSpeaker(line.kind)) continue
      const name = speakerText(line).trim()
      if (!name || names.has(name)) continue
      names.add(name)
      scene.speakers.push({ name, key: line.key })
    } while (scene.end < lines.length && lines[scene.end].kind !== 'scene_heading')
    result.push(scene)
    start = scene.end
  }
  return result
}

export interface SceneMatch {
  scene: SceneRange
  targetKey: string
  speaker?: string
}

export function filterScenes(index: readonly SceneRange[], filter: string): SceneMatch[] {
  const query = fold(filter)
  const hits: SceneMatch[] = []
  for (const scene of index) {
    if (!query || fold(scene.number).includes(query) || fold(scene.title).includes(query)) {
      hits.push({ scene, targetKey: scene.key })
    } else {
      const speaker = scene.speakers.find(item => fold(item.name).includes(query))
      if (speaker) hits.push({ scene, targetKey: speaker.key, speaker: speaker.name })
    }
  }
  return hits
}

export function canMoveScene(index: readonly SceneRange[], position: number, direction: -1 | 1) {
  if (direction !== -1 && direction !== 1) return false
  const active = index[position]
  const neighbor = index[position + direction]
  return !!active && !!neighbor && !active.preamble && !neighbor.preamble &&
    !active.readOnly && !neighbor.readOnly
}

// Always derive ranges from the supplied snapshot. Stale offsets from a filtered
// list can otherwise split scenes or move a newly inserted reference block.
export function moveScene(lines: Elements, activeKey: string, direction: -1 | 1): Elements {
  const offset = lines.findIndex(line => line.key === activeKey)
  if (offset < 0 || lines.some((line, i) => i !== offset && line.key === activeKey)) return lines
  const index = sceneIndex(lines)
  const at = index.findIndex(scene => scene.start <= offset && offset < scene.end)
  if (!canMoveScene(index, at, direction)) return lines
  const first = index[Math.min(at, at + direction)]
  const second = index[Math.max(at, at + direction)]
  return [
    ...lines.slice(0, first.start), ...lines.slice(second.start, second.end),
    ...lines.slice(first.start, first.end), ...lines.slice(second.end),
  ]
}
