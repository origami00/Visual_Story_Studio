import { fits, leaves, projected, validLayout, type Node, type Rect, type View } from './layout'
import { validWindowSlots } from './workspaceWindows/layout'
import type { Spec } from './workspaceWindows/api'

export const names = { tree: '作品目录', script: '正文', properties: '属性', preview: '对照阅读', history: '版本历史' }
const script: View = { id: 'script', kind: 'script' }
export const initial: Node = {
  id: 'left', axis: 'x', ratio: .19, first: { id: 'tree', kind: 'tree' },
  second: {
    id: 'right', axis: 'x', ratio: .6 / .81,
    first: script, second: { id: 'properties', kind: 'properties' },
  },
}

export type TaskLayout = { projectId: string; slots: Spec[] }
export type TaskWindows = {
  projectId: string
  documentId?: string
  capture: () => Promise<Spec[]>
  restore: (slots: Spec[]) => Promise<void>
}
export type ApplyLayout = { task?: TaskLayout; temporary?: boolean }
export type Template = { name: string; layout: Node; task?: TaskLayout }
export const presets: readonly Template[] = [
  { name: '标准写作', layout: initial },
  { name: '对照写作', layout: {
    id: 'pair', axis: 'x', ratio: .54, first: script, second: { id: 'preview', kind: 'preview' },
  } },
  { name: '版本回看', layout: {
    id: 'review', axis: 'x', ratio: .66, first: script, second: { id: 'history', kind: 'history' },
  } },
]

export type Layouts = { active: Node; previous: Node | null; templates: Template[] }
const key = 'vss.writer.areas.v2'
const legacyKey = 'vss.writer.areas.v1'
type Preferences = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>
const sizeLimit = 262144
const invalid = '无法读取本机布局。原配置已保留，预设仍可在当前窗口使用。'
const projectIdPattern = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u
export const maxTemplates = 32
export const nameLimit = 40

export function nameError(value: string, templates: Template[]) {
  const name = value.trim()
  if (!name || !/[^\s\u200b-\u200f\ufeff]/u.test(name)) return '请输入模板名称。'
  if (name.length > nameLimit || /[\u0000-\u001f\u007f\u2028-\u202e\u2066-\u2069]/u.test(name))
    return '请使用简短的单行名称。'
  const normalize = (s: string) => s.normalize('NFKC').toLowerCase()
  const taken = ['上次布局', ...presets.map(p => p.name), ...templates.map(t => t.name)]
  if (taken.some(n => normalize(n) === normalize(name))) return '名称已使用，请换一个。'
  if (templates.length >= maxTemplates) return '已保存 32 个模板，请先删除不需要的模板。'
  return ''
}

function validTask(value: TaskLayout) {
  return value && Object.keys(value).length === 2 && typeof value.projectId === 'string' &&
    value.projectId.length === 36 && projectIdPattern.test(value.projectId) && validWindowSlots(value.slots)
}

function validLayouts(value: Layouts) {
  if (!value || Object.keys(value).length !== 3 || !validLayout(value.active) ||
      (value.previous !== null && !validLayout(value.previous)) ||
      !Array.isArray(value.templates) || value.templates.length > maxTemplates) return false
  return value.templates.every((item, i, all) => item &&
    (item.task === undefined ? Object.keys(item).length === 2 : Object.keys(item).length === 3 && validTask(item.task)) &&
    typeof item.name === 'string' && item.name === item.name.trim() &&
    !nameError(item.name, all.slice(0, i)) && validLayout(item.layout))
}

function schemaVersion(layouts: Layouts) {
  return layouts.templates.some(template => template.task) ? 3 : 2
}

export function templatesForProject(templates: readonly Template[], projectId?: string) {
  return templates.filter(template => !template.task || template.task.projectId === projectId)
}

/** Device UI preferences only. Project-specific templates store window scopes and placement. */
export class LayoutStore {
  readonly initial: Layouts = { active: initial, previous: null, templates: [] }
  readonly warning?: string
  private raw: string | null = null
  private legacyRaw: string | null = null
  private revision = 0

  constructor(private readonly storage: () => Preferences = () => localStorage) {
    try {
      this.raw = storage().getItem(key)
      if (this.raw !== null) {
        if (this.raw.length > sizeLimit) throw new Error()
        const record = JSON.parse(this.raw)
        if (Object.keys(record).length !== 3 ||
            !Number.isSafeInteger(record.revision) || record.revision < 1 ||
            !validLayouts(record.layouts) || record.layout_schema_version !== schemaVersion(record.layouts)) throw new Error()
        this.initial = record.layouts
        this.revision = record.revision
        return
      }
      const old = storage().getItem(legacyKey)
      this.legacyRaw = old
      if (old !== null) {
        if (old.length >= 16384) throw new Error()
        const legacy: unknown = JSON.parse(old)
        if (!validLayout(legacy)) throw new Error()
        this.initial.active = legacy
      }
    } catch {
      this.warning = invalid
    }
  }

  async write(value: Layouts, restoreWindows?: () => Promise<void>) {
    if (this.warning) throw new Error(this.warning)
    const layouts = structuredClone(value)
    if (!validLayouts(layouts)) throw new Error('布局中有无法保存的区域或模板。')
    const commit = async () => {
      const revision = this.revision + 1
      const raw = JSON.stringify({ layout_schema_version: schemaVersion(layouts), revision, layouts })
      if (!Number.isSafeInteger(revision) || raw.length > sizeLimit) throw new Error('布局配置超出限制。')
      const storage = this.storage()
      if (storage.getItem(key) !== this.raw || (this.raw === null && storage.getItem(legacyKey) !== this.legacyRaw))
        throw new Error('其他窗口已修改布局，请重新打开工作区。')
      storage.setItem(key, raw)
      if (restoreWindows) {
        try { await restoreWindows() }
        catch (cause) {
          try {
            if (storage.getItem(key) !== raw) throw new Error()
            if (this.raw === null) storage.removeItem(key)
            else storage.setItem(key, this.raw)
          } catch {
            throw new Error('辅助窗口恢复失败，布局设置已变化。请重新打开工作区检查布局。', { cause })
          }
          throw cause
        }
      }
      this.raw = raw
      this.revision = revision
    }
    // Serialize the read / compare / write sequence across WebView instances.
    if (globalThis.navigator?.locks) await navigator.locks.request(key, commit)
    else await commit()
  }
}

/** Compare the complete layout. A narrow screen may be hiding an open editor. */
export function planTemplate(current: Node, target: Node, bounds: Pick<Rect, 'width' | 'height'>) {
  // React keys identify live editors. Reserve exact matches before pairing
  // any remaining views by kind, so repeated reference panes keep their state.
  const available = new Set(leaves(current))
  const ids = new Set(Array.from(available, v => v.id))
  const matches = new Map<string, View>()
  const slots = leaves(target)
  const reserved = new Set(slots.map(v => v.id))
  for (const exact of [true, false]) {
    for (const slot of slots) {
      if (matches.has(slot.id)) continue
      const view = [...available].find(v => v.kind === slot.kind && (!exact || v.id === slot.id))
      if (view) {
        matches.set(slot.id, view)
        available.delete(view)
      }
    }
  }
  const added: View[] = []
  let serial = 0
  function bind(node: Node): Node {
    const match = matches.get(node.id)
    if (match) return match
    let id = node.id
    if (ids.has(id)) {
      do { id = 'slot-' + ++serial } while (ids.has(id) || reserved.has(id))
    }
    ids.add(id)
    if ('kind' in node) {
      const view = { ...node, id }
      added.push(view)
      return view
    }
    return { ...node, id, first: bind(node.first), second: bind(node.second) }
  }
  const next = bind(target)
  const visible = fits(next, bounds) ? next : projected(next, bounds.width, bounds.height, 'script')
  const shown = new Set(leaves(visible).map(v => v.id))
  return {
    next,
    added,
    removed: [...available],
    hidden: leaves(next).filter(v => !shown.has(v.id)),
  }
}
