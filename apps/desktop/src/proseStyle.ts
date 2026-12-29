export type FontFace = 'sans' | 'serif' | 'mono'
export const proseFonts = {
  sans: '"Microsoft YaHei UI", "Noto Sans SC", sans-serif',
  serif: '"Noto Serif SC", "SimSun", "Songti SC", serif',
  mono: '"Cascadia Mono", "Consolas", "Microsoft YaHei UI", monospace',
}
export interface ProsePreferences {
  face: FontFace
  readSize: number
  lineHeight: number
  width: number
  paragraphGap: number
  indent: boolean
}

export const defaultProse: ProsePreferences = {
  face: 'sans', readSize: 18, lineHeight: 1.89, width: 720, paragraphGap: 0.35, indent: false,
}

const prefKey = 'vss.writer.prose.v1'
const lineHeights = [1.5, 1.7, 1.89, 2.1, 2.4]
export const proseChoices = {
  lineHeight: lineHeights,
  width: [520, 620, 720, 840, 960],
  paragraphGap: [0, 0.35, 0.7, 1],
  readSize: Array.from({length: 19}, (_, i) => i + 14),
}

function stored(key: string): Record<string, unknown> {
  try {
    const data: unknown = JSON.parse(localStorage.getItem(key) ?? '{}')
    return data && typeof data === 'object' && !Array.isArray(data) ? data as Record<string, unknown> : {}
  } catch { return {} }
}

function save(key: string, data: unknown) {
  try { localStorage.setItem(key, JSON.stringify(data)) } catch { /* Reading also works without storage. */ }
}

function sanitize(data: Partial<Record<keyof ProsePreferences, unknown>>): ProsePreferences {
  const prefs = { ...defaultProse }
  if (data.face === 'sans' || data.face === 'serif' || data.face === 'mono') prefs.face = data.face
  for (const key of ['lineHeight','width','paragraphGap','readSize'] as const) {
    const value = data[key]
    if (typeof value === 'number' && proseChoices[key].includes(value)) prefs[key] = value
  }
  if (typeof data.indent === 'boolean') prefs.indent = data.indent
  return prefs
}

export const loadProse = () => sanitize(stored(prefKey))
export const saveProse = (prefs: ProsePreferences) => save(prefKey, sanitize(prefs))

export type ReadingMode = 'chapter' | 'continuous'
export interface ReadingMark {
  id: string
  paragraph: number // -1 is the chapter heading
  fraction: number // distance through the paragraph, independent of font metrics
  mode: ReadingMode
}
export function readingKey(projectId: string, workId: string, slot: string) {
  return 'vss.reader.position.v1.' + JSON.stringify([projectId, workId, slot])
}
export function loadMark(key: string, activeIds: string[], fallback: string): ReadingMark {
  const data = stored(key)
  const valid = typeof data.id === 'string' && activeIds.includes(data.id)
  return {
    id: valid ? data.id as string : activeIds.includes(fallback) ? fallback : (activeIds[0] ?? ''),
    paragraph: valid && typeof data.paragraph === 'number' && Number.isSafeInteger(data.paragraph)
      ? Math.max(-1, data.paragraph) : -1,
    fraction: valid && typeof data.fraction === 'number' && Number.isFinite(data.fraction)
      ? Math.max(0, Math.min(1, data.fraction)) : 0,
    mode: data.mode === 'continuous' ? 'continuous' : 'chapter',
  }
}
export function saveMark(key: string, {id, paragraph, fraction, mode}: ReadingMark) {
  save(key, {id, paragraph, fraction, mode})
}
