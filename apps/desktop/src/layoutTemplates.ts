import {uniqueConfigJson} from './layoutConfigJson'
import { fits, leaves, projected, validLayout, type Node, type Rect, type View } from './layout'
import { validWindowSlots } from './workspaceWindows/layout'
import type { Spec } from './workspaceWindows/api'
import {beginIntent,clearIntent,intentKey,layoutKey,legacyLayoutKey,lockDevice,preserve,readIntent,sameSource,source,type Source} from './layoutRecoveryProtocol'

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
const key = layoutKey
const legacyKey = legacyLayoutKey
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
  private captured?:Source
  readonly recovery?:{reason:string;choices:('keep'|'previous'|'safe')[]}

  constructor(private readonly storage: () => Preferences = () => localStorage) {
    try {
      this.captured=source(storage())
      this.raw = this.captured.primary
      if(this.captured.intent!==null)throw Error('上次辅助窗口布局恢复未确认。请打开布局恢复与诊断；不会自动重试窗口操作。')
      if (this.raw !== null) {
        if (this.raw.length > sizeLimit) throw new Error()
        const record = uniqueConfigJson(this.raw,sizeLimit) as {revision:number;layouts:Layouts;layout_schema_version:number}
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
        const legacy: unknown = uniqueConfigJson(old,16384)
        if (!validLayout(legacy)) throw new Error()
        this.initial.active = legacy
      }
    } catch {
      const diagnosis=this.diagnose()
      this.recovery=diagnosis
      this.warning = diagnosis?.reason ?? invalid
    }
  }

  async write(value: Layouts, restoreWindows?: () => Promise<void>) {
    if (this.warning) throw new Error(this.warning)
    const base={raw:this.raw,legacy:this.legacyRaw,revision:this.revision}
    const layouts = structuredClone(value)
    if (!validLayouts(layouts)) throw new Error('布局中有无法保存的区域或模板。')
    const commit = async () => {
      const revision = base.revision + 1
      const raw = JSON.stringify({ layout_schema_version: schemaVersion(layouts), revision, layouts })
      if (!Number.isSafeInteger(revision) || raw.length > sizeLimit) throw new Error('布局配置超出限制。')
      const storage = this.storage()
      if (storage.getItem(key) !== base.raw || (base.raw === null && storage.getItem(legacyKey) !== base.legacy))
        throw new Error('其他窗口已修改布局，请重新打开工作区。')
      if(storage.getItem(intentKey)!==null)throw Error('上次辅助窗口恢复尚未确认，请先打开布局恢复与诊断。')
      const intent=restoreWindows?beginIntent(storage,raw):undefined
      storage.setItem(key, raw)
      if(storage.getItem(key)!==raw)throw Error('布局写入读回不一致，原配置与恢复意图已保留。')
      if (restoreWindows) {
        try { await restoreWindows() }
        catch (cause) {
          try {
            if (storage.getItem(key) !== raw) throw new Error()
            if (base.raw === null) storage.removeItem(key)
            else storage.setItem(key, base.raw)
            if(intent)clearIntent(storage,intent,base.raw)
          } catch {
            throw new Error('辅助窗口恢复失败，布局设置已变化。请重新打开工作区检查布局。', { cause })
          }
          throw cause
        }
      }
      if(intent)clearIntent(storage,intent,raw)
      this.raw = raw
      this.revision = revision
    }
    // Serialize the read / compare / write sequence across WebView instances.
    await lockDevice(commit)
  }
  private classify(raw:string|null,legacy:string|null):'valid'|'corrupt'|'future'|'unknown' {
    if(raw===null){if(legacy===null)return 'valid';try{return legacy.length<16384&&validLayout(uniqueConfigJson(legacy,16384))?'valid':'unknown'}catch{return 'unknown'}}
    if(raw.length>sizeLimit)return 'unknown'
    try{
      const record=uniqueConfigJson(raw,sizeLimit) as {layout_schema_version:number;revision:number;layouts:Layouts}
      if(record&&Number.isSafeInteger(record.layout_schema_version)&&record.layout_schema_version>3)return 'future'
      if(!record||Object.keys(record).sort().join()!=='layout_schema_version,layouts,revision'||![2,3].includes(record.layout_schema_version))return 'unknown'
      return Number.isSafeInteger(record.revision)&&record.revision>=1&&validLayouts(record.layouts)&&record.layout_schema_version===schemaVersion(record.layouts)?'valid':'corrupt'
    }catch{return 'unknown'}
  }
  private diagnose():{reason:string;choices:('keep'|'previous'|'safe')[]}|undefined {
    if(!this.captured)return
    const current=this.classify(this.captured.primary,this.captured.legacy)
    if(current==='future')return {reason:'此配置来自较新版本，原值保持只读；不会用旧版布局覆盖。',choices:[]}
    if(this.captured.intent!==null){
      try{
        const intent=readIntent(this.captured.intent)!
        const choices:('keep'|'previous'|'safe')[]=[]
        if(current==='valid')choices.push('keep')
        if(this.captured.primary===intent.attempted&&this.captured.legacy===intent.legacy&&this.classify(intent.before,intent.legacy)==='valid')choices.push('previous')
        return {reason:this.captured.primary===intent.attempted?'上次辅助窗口恢复中断或未确认。仅恢复配置，不会自动重试窗口操作。':this.captured.primary===intent.before&&this.captured.legacy===intent.legacy?'上次写入尚未完成或已还原，当前原配置保留；不会自动重试窗口操作。':'配置与未完成意图不同，可能已被其他窗口改动；不会自动回退。',choices}
      }catch{return {reason:'恢复意图版本或结构无法辨识，原配置与意图保持只读。',choices:[]}}
    }
    if(current==='corrupt')return {reason:'已识别为本版本布局，但区域或模板结构损坏。修复前必须保全原始值。',choices:['safe']}
    if(current==='unknown')return {reason:'配置版本或内容无法辨识，原值保持只读；可以先保全，不进行猜测覆盖。',choices:[]}
  }
  recoveryPreview(choice:'keep'|'previous'|'safe'):Layouts|undefined {
    if(!this.captured||!this.recovery?.choices.includes(choice))return
    if(choice==='safe')return {active:structuredClone(initial),previous:null,templates:[]}
    const intent=choice==='previous'?readIntent(this.captured.intent):undefined
    const raw=intent?intent.before:this.captured.primary,legacy=intent?intent.legacy:this.captured.legacy
    if(this.classify(raw,legacy)!=='valid')return
    if(raw!==null)return (uniqueConfigJson(raw,sizeLimit) as {layouts:Layouts}).layouts
    return {active:legacy===null?initial:uniqueConfigJson(legacy,16384) as Node,previous:null,templates:[]}
  }
  async recover(choice:'keep'|'previous'|'safe'|'preserve',confirmed:boolean){
    if(!confirmed)throw Error('请先核对恢复范围并明确确认。')
    const captured=this.captured,diagnosis=this.recovery
    if(!captured||!diagnosis||(choice!=='preserve'&&!diagnosis.choices.includes(choice)))throw Error('此恢复选项不可用，请重新核验。')
    return lockDevice(async()=>{
      const storage=this.storage()
      if(!sameSource(storage,captured))throw Error('其他窗口已改变配置，请重新打开恢复面板核验。')
      const backup=preserve(storage,captured,diagnosis.reason)
      if(choice==='preserve')return {backup,changed:false}
      let next=captured.primary
      if(choice==='previous')next=readIntent(captured.intent)!.before
      if(choice==='safe'){
        const old=uniqueConfigJson(captured.primary!,sizeLimit) as {revision:unknown}
        const revision=typeof old.revision==='number'&&Number.isSafeInteger(old.revision)&&old.revision>=1?old.revision+1:Math.max(1,Date.now())
        if(!Number.isSafeInteger(revision))throw Error('布局修订计数无法安全推进；保全副本保留，原配置未改动。')
        const layouts={active:structuredClone(initial),previous:null,templates:[]}
        if(!validLayouts(layouts))throw Error('安全布局未通过校验；原配置未改动。')
        next=JSON.stringify({layout_schema_version:2,revision,layouts})
      }
      if(!sameSource(storage,captured))throw Error('保全后配置已变化，停止修复；保全副本保留。')
      if(next!==captured.primary){if(next===null)storage.removeItem(key);else storage.setItem(key,next)}
      if(storage.getItem(key)!==next)throw Error('恢复写入未能核对，保全副本与原意图保留。')
      if(captured.intent!==null)clearIntent(storage,captured.intent,next,captured.legacy)
      return {backup,changed:true}
    })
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
