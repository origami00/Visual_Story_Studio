import type { ProjectSummary } from '../native'

export type Shelf = 'all' | 'pinned' | 'recent' | 'hidden'
export type Preferences = { pinned: string[]; hidden: string[]; recent: string[] }
export type ProjectAction =
  | { type: 'pin' | 'unpin' | 'hide' | 'restore' | 'opened' | 'forget'; id: string }
  | { type: 'clearRecent' }

function normalize(text: string) {
  return text.normalize('NFKC').toLowerCase().replaceAll('\\', '/')
}

// Only native summaries can populate the library. An unavailable registration
// leaves its preferences intact for the next successful refresh.
export function filterProjects(
  items: readonly ProjectSummary[], prefs: Preferences, shelf: Shelf, query: string,
): ProjectSummary[] {
  const words = normalize(query).match(/\S+/gu) ?? []
  const byId = new Map(items.map(item => [item.id, item]))
  const hidden = new Set(prefs.hidden)
  const order = shelf === 'all' ? new Set([...prefs.pinned, ...prefs.recent, ...byId.keys()]) : prefs[shelf]
  const result: ProjectSummary[] = []
  for (const id of order) {
    const item = byId.get(id)
    if (!item || hidden.has(id) !== (shelf === 'hidden')) continue
    if (words.length) {
      const fields = [item.title, item.path, id].map(normalize)
      if (!words.every(word => fields.some(field => field.includes(word)))) continue
    }
    result.push(item)
  }
  return result
}

const key = 'vss.writer.project-center.v1'
const maxLength = 262144
const unreadable = '无法读取本机项目列表偏好，原记录已保留。'
const unsaved = '无法保存本机项目列表偏好，请检查可用空间和存储权限。'
const changed = '其他窗口已更改项目列表偏好，请刷新后重试。'
const empty = (): Preferences => ({ pinned: [], hidden: [], recent: [] })
class PreferenceError extends Error {}

// Mirror ids::valid_id. Never put titles, paths or an entire native result in preferences.
function validId(id: unknown): id is string {
  return typeof id === 'string' && id.length === 36 &&
    /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u.test(id)
}
function validList(ids: unknown): ids is string[] {
  return Array.isArray(ids) && ids.every(validId) && new Set(ids).size === ids.length
}

function read() {
  try {
    const raw = localStorage.getItem(key)
    if (raw === null) return { raw, prefs: empty() }
    if (raw.length > maxLength) throw new Error()
    const data = JSON.parse(raw)
    if (!data || data.version !== 1 || Object.keys(data).length !== 4 ||
        !validList(data.pinned) || !validList(data.hidden) || !validList(data.recent)) throw new Error()
    const prefs: Preferences = { pinned: data.pinned, hidden: data.hidden, recent: data.recent }
    return { raw, prefs }
  } catch {
    throw new PreferenceError(unreadable)
  }
}

function apply(prefs: Preferences, action: ProjectAction): Preferences {
  if (action.type === 'clearRecent') return { ...prefs, recent: [] }
  const { id } = action
  if (!validId(id)) throw new PreferenceError('项目标识无效，请刷新项目列表。')
  const without = (ids: string[]) => ids.filter(value => value !== id)
  const mark = (ids: string[]) => ids.includes(id) ? ids : [id, ...ids]
  switch (action.type) {
    case 'pin': return { ...prefs, pinned: mark(prefs.pinned) }
    case 'unpin': return { ...prefs, pinned: without(prefs.pinned) }
    case 'hide': return { ...prefs, hidden: mark(prefs.hidden) }
    case 'restore': return { ...prefs, hidden: without(prefs.hidden) }
    case 'opened': return { ...prefs, hidden: without(prefs.hidden), recent: [id, ...without(prefs.recent)] }
    case 'forget': return { ...prefs, recent: without(prefs.recent) }
    default: throw new PreferenceError('无法识别项目列表操作。')
  }
}

export class ProjectPreferences {
  readonly initial: Preferences
  readonly warning?: string

  constructor() {
    try { this.initial = read().prefs }
    catch { this.initial = empty(); this.warning = unreadable }
  }

  async update(action: ProjectAction): Promise<Preferences> {
    if (this.warning) throw new Error(this.warning)
    const intent = { ...action }
    // Apply just the requested change to the latest snapshot inside the lock.
    // A stale window must never rewrite all three lists from its rendered state.
    const commit = () => {
      const { raw, prefs } = read()
      const next = apply(prefs, intent)
      if (JSON.stringify(next) === JSON.stringify(prefs)) return prefs
      const encoded = JSON.stringify({ version: 1, ...next })
      if (encoded.length > maxLength) throw new PreferenceError('项目列表偏好已满，无法保存。可先清空最近记录。')
      if (localStorage.getItem(key) !== raw) throw new PreferenceError(changed)
      localStorage.setItem(key, encoded)
      return next
    }
    try {
      if (globalThis.navigator?.locks) return await navigator.locks.request(key, commit)
      return commit()
    } catch (error) {
      throw error instanceof PreferenceError ? error : new Error(unsaved)
    }
  }
}

// Call only after a successful native open or create. The caller may report
// preference errors separately without rolling back the working project.
export async function recordProjectOpened(id: string): Promise<void> {
  await new ProjectPreferences().update({ type: 'opened', id })
}
