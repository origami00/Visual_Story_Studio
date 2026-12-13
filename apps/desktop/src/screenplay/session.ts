import { DraftQueue } from '../draftQueue'
import {
  dialogueLabels, hasSpeaker, kinds, settingLabels,
  type CharacterOption, type Element, type Elements, type NewKey,
} from './model'

interface Identity {
  kind: 'screenplay'
  projectId: string
  workId: string
  documentId: string
}
export interface ScriptSnapshot extends Identity {
  revision: number
  title: string
  lines: Elements
}
export interface SaveRequest extends Identity {
  expectedRevision: number
  commandId: string
  lines: Elements
}
export interface SaveReceipt extends Identity {
  commandId: string
  revision: number
}

/** The trusted host validates scope, permissions, references and revision in one
 * transaction. It must bind a command ID to the entire request, including order. */
export interface ScriptHost {
  save(request: SaveRequest): Promise<SaveReceipt>
  stageDraft?(request:SaveRequest):Promise<void>
  clearDraft?(identity:Identity & {expectedRevision:number}):Promise<void>
  // Read-only. null is a *confirmed* non-commit with the base still current.
  // If uncertain, unauthorized or out of date, the host must reject instead.
  checkReceipt?(request: SaveRequest): Promise<SaveReceipt | null>
}

const messages = {
  CHECKPOINT_FAILED: '恢复草稿尚未暂存，请保留当前输入并重试保存。',
  INVALID_SCRIPT: '剧本身份或内容格式无效，已停止写入。',
  INVALID_CHARACTER: '人物关联不可用，请重新选择人物或解除关联。',
  INVALID_SOURCE: '段落来源无法核实，已保留当前稿件。',
  READ_ONLY: '不能改写、移除或跨越只读引用。',
  BUSY: '剧本正在保存，请稍候。',
  RECEIPT_UNAVAILABLE: '无法核实上一次保存。请保留新稿，暂勿关闭。',
  INVALID_RECEIPT: '剧本保存回执不匹配，请保留稿件并重试。',
  REVISION_CONFLICT: '剧本版本已变化，请另存当前稿件后重新打开。',
  IDEMPOTENCY_KEY_REUSED: '剧本保存标识冲突，已停止写入。请保留稿件。',
  COMMAND_PERMISSION_DENIED: '没有剧本保存权限，请保留稿件并核对项目。',
  SAVE_FAILED: '剧本未能保存，请保留稿件并重试。',
  COMMIT_UNKNOWN: '尚未确认剧本是否已保存，请保留稿件并重试。',
}
type Code = keyof typeof messages
export class ScriptSessionError extends Error {
  readonly code: Code
  constructor(code: Code) {
    super(messages[code])
    this.code = code
  }
}
function fail(code: Code): never { throw new ScriptSessionError(code) }

const sceneFields = ['setting', 'location', 'time', 'number'] as const
const speechFields = ['characterId', 'characterNameSnapshot', 'delivery', 'parenthetical', 'dialogueType'] as const

function fields(value: object, allowed: readonly string[]) {
  if (value === null || typeof value !== 'object') return false
  const prototype = Object.getPrototypeOf(value)
  return (!prototype || Object.getPrototypeOf(prototype) === null) && Object.keys(value).every(k => allowed.includes(k))
}
function text(value: unknown): value is string {
  // Unpaired UTF-16 surrogates cannot survive a Rust String round trip.
  return typeof value === 'string' && !/[\ud800-\udfff]/u.test(value)
}
function id(value: unknown) {
  return text(value) && value.trim() !== '' && !value.includes('\0')
}

function validate(lines: Elements) {
  if (!Array.isArray(lines) || !lines.length) fail('INVALID_SCRIPT')
  const seen = new Set<string>()
  for (const line of lines) {
    if (!fields(line, ['key', 'kind', 'text', 'scene', 'speech', 'sourceKeys', 'readOnly']) ||
        !id(line.key) || seen.has(line.key) || !kinds.includes(line.kind) || !text(line.text) ||
        (line.readOnly !== undefined && typeof line.readOnly !== 'boolean')) fail('INVALID_SCRIPT')
    seen.add(line.key)
    const { scene, speech, sourceKeys } = line
    if (scene !== undefined && (line.kind !== 'scene_heading' || !fields(scene, sceneFields) ||
        !sceneFields.every(k => scene[k] === undefined || text(scene[k])) ||
        (scene.setting !== undefined && !Object.hasOwn(settingLabels, scene.setting)))) fail('INVALID_SCRIPT')
    if (speech !== undefined && (!hasSpeaker(line.kind) || !fields(speech, speechFields) ||
        !speechFields.every(k => speech[k] === undefined || text(speech[k])) ||
        (speech.characterId !== undefined && !id(speech.characterId)) ||
        (speech.dialogueType !== undefined && !Object.hasOwn(dialogueLabels, speech.dialogueType)))) fail('INVALID_SCRIPT')
    if (sourceKeys !== undefined && (!Array.isArray(sourceKeys) || new Set(sourceKeys).size !== sourceKeys.length ||
        sourceKeys.includes(line.key) || !Array.from(sourceKeys).every(id))) fail('INVALID_SOURCE')
  }
}

function sameSources(a?: readonly string[], b?: readonly string[]) {
  return a === b || (!!a && !!b && a.length === b.length && a.every((k, i) => k === b[i]))
}
function sameLine(a: Element, b: Element) {
  return !!b && a.key === b.key && a.kind === b.kind && a.text === b.text && a.readOnly === b.readOnly &&
    sameSources(a.sourceKeys, b.sourceKeys) &&
    (a.scene === b.scene || (!!a.scene && !!b.scene && sceneFields.every(k => a.scene?.[k] === b.scene?.[k]))) &&
    (a.speech === b.speech || (!!a.speech && !!b.speech && speechFields.every(k => a.speech?.[k] === b.speech?.[k])))
}
function same(a: Elements, b: Elements) {
  return a.length === b.length && a.every((line, i) => sameLine(line, b[i]))
}

interface Origin {
  region: number
  reference?: Element
  sourceKeys?: readonly string[]
  characterId?: string
}
interface SourceAlias {
  original: readonly string[]
  normalized: readonly string[]
}

/** One instance per trusted document projection. No browser persistence or
 * fallback to the novel writer. Only a matching receipt advances the baseline. */
export class ScriptSession {
  private readonly identity: Identity
  private readonly host: ScriptHost
  private readonly newKey: NewKey
  private characters = new Set<string>()
  private readonly commands = new Set<string>()
  private readonly origins = new Map<string, Origin>()
  private readonly inherited = new Set<string>()
  private readonly editableSources = new Set<string>()
  private readonly uncommitted = new Map<string, Pick<Origin, 'region' | 'sourceKeys'>>()
  private readonly aliases = new Map<string, SourceAlias>()
  private pendingKeys = new Set<string>()
  private preparingKeys = new Set<string>()
  private referenceCount = 0
  private saved: Elements
  private version: number
  private unresolved?: SaveRequest
  private locked?: Code
  private writing = false
  private readonly drafts = new DraftQueue()

  constructor(initial: ScriptSnapshot, host: ScriptHost, newKey: NewKey, characters: readonly CharacterOption[]) {
    if (!fields(initial, ['kind', 'projectId', 'workId', 'documentId', 'revision', 'title', 'lines']) ||
        initial.kind !== 'screenplay' || !id(initial.projectId) || !id(initial.workId) || !id(initial.documentId) ||
        !Number.isSafeInteger(initial.revision) || initial.revision < 0 || !text(initial.title) ||
        !Array.isArray(characters) || typeof host?.save !== 'function' || typeof newKey !== 'function') fail('INVALID_SCRIPT')
    this.setCharacters(characters)
    validate(initial.lines)
    const { kind, projectId, workId, documentId } = initial
    this.identity = { kind, projectId, workId, documentId }
    this.host = host
    this.newKey = newKey
    this.saved = structuredClone(initial.lines)
    this.version = initial.revision
    this.remember(this.saved)
  }

  setCharacters(options: readonly CharacterOption[]) {
    const ids = new Set<string>()
    if (!Array.isArray(options)) fail('INVALID_CHARACTER')
    for (const option of options) {
      if (!id(option?.id) || !text(option.name) || ids.has(option.id)) fail('INVALID_CHARACTER')
      ids.add(option.id)
    }
    this.characters = ids
  }

  get revision() { return this.version }
  get pending() { return !!this.unresolved }
  get busy() { return this.writing }
  isDirty(lines: Elements) {
    if (this.pending) return true
    if (!this.aliases.size) return !same(this.saved, lines)
    return this.saved.length !== lines.length ||
      this.saved.some((line, i) => !lines[i] || !sameLine(line, this.restoreAlias(lines[i])))
  }
  // A new line in an unresolved request might already exist on disk. Preserve
  // its key through the read-only check and validate again after resolution.
  isKnownSource(key: string) {
    return this.origins.has(key) || this.inherited.has(key) || (this.pending && this.pendingKeys.has(key)) || (this.writing && this.preparingKeys.has(key))
  }

  private remember(lines: Elements) {
    // Retain keys across undo/redo without keeping deleted editable text alive.
    let region = 0
    for (const line of lines) {
      this.uncommitted.delete(line.key)
      this.origins.set(line.key, {
        region, reference: line.readOnly ? line : undefined,
        sourceKeys: line.sourceKeys, characterId: line.speech?.characterId,
      })
      for (const key of line.sourceKeys ?? []) {
        this.inherited.add(key)
        if (!line.readOnly) this.editableSources.add(key)
      }
      if (line.readOnly) region++
    }
    this.referenceCount = region
  }

  // Only a definitive refusal or a negative receipt can retire an in-flight
  // parent. Its request was already validated and contains normalized sources.
  private abandonLines(lines:Elements) {
    let region = 0
    for (const line of lines) {
      if (line.readOnly) region++
      else if (!this.origins.has(line.key)) this.uncommitted.set(line.key, { region, sourceKeys: line.sourceKeys })
    }
  }
  private notCommitted(request:SaveRequest){this.abandonLines(request.lines);this.unresolved=undefined}

  // Undo frames keep their original keys. Bind the rewrite to the exact child
  // and source list so that saving its parent later cannot reparent this child.
  private restoreAlias(line: Element): Element {
    const alias = this.aliases.get(line.key)
    return alias && sameSources(alias.original, line.sourceKeys)
      ? { ...line, sourceKeys: alias.normalized } : line
  }

  private normalize(lines: Elements): Elements {
    if (!this.uncommitted.size && !this.aliases.size) return lines
    let region = 0
    return lines.map(line => {
      if (line.readOnly) { region++; return line }
      if (!line.sourceKeys?.length) return line
      if (this.aliases.has(line.key) || this.origins.has(line.key) || this.uncommitted.has(line.key)) {
        return this.restoreAlias(line)
      }
      const sources = new Set<string>()
      let changed = false
      for (const key of line.sourceKeys) {
        const absent = !this.isKnownSource(key) && this.uncommitted.get(key)
        if (!absent) { sources.add(key); continue }
        if (absent.region !== region) fail('READ_ONLY')
        changed = true
        for (const ancestor of absent.sourceKeys ?? []) sources.add(ancestor)
      }
      return changed ? { ...line, sourceKeys: [...sources] } : line
    })
  }

  private verify(lines: Elements) {
    let region = 0
    for (const line of lines) {
      const origin = this.origins.get(line.key)
      const prior = origin ?? this.uncommitted.get(line.key)
      if (prior && prior.region !== region) fail('READ_ONLY')
      if (origin?.reference) {
        if (!sameLine(line, origin.reference)) fail('READ_ONLY')
        region++
        continue
      }
      if (line.readOnly) fail('READ_ONLY')
      if (prior && !sameSources(prior.sourceKeys, line.sourceKeys)) fail('INVALID_SOURCE')
      if (!origin) {
        if (this.inherited.has(line.key)) fail('INVALID_SOURCE')
        for (const key of line.sourceKeys ?? []) {
          const source = this.origins.get(key)
          if (!this.isKnownSource(key) || source?.reference ||
              (this.inherited.has(key) && !source && !this.editableSources.has(key))) fail('INVALID_SOURCE')
          if (source && source.region !== region) fail('READ_ONLY')
        }
      }
      // Historic snapshots survive a missing cast entry. New links must be explicit.
      const actor = line.speech?.characterId
      if (actor && actor !== origin?.characterId && !this.characters.has(actor)) fail('INVALID_CHARACTER')
    }
    if (region !== this.referenceCount) fail('READ_ONLY')
  }

  private queueDraft(lines:Elements) {
    if(!this.host.stageDraft)return Promise.resolve(false)
    const version=this.version
    const commandId=this.newKey()
    if(!id(commandId)||this.commands.has(commandId))fail('IDEMPOTENCY_KEY_REUSED')
    this.commands.add(commandId)
    const request={...this.identity,expectedRevision:version,commandId,lines:structuredClone(lines)}
    return this.drafts.stage(()=>this.host.stageDraft!(request),()=>this.version===version)
  }
  async checkpoint(lines:Elements):Promise<boolean> {
    if(this.writing||this.drafts.closed||!this.host.stageDraft)return false
    validate(lines);const submitted=structuredClone(lines)
    if(this.unresolved){this.writing=true;try{await this.resolve(this.unresolved,'check')}finally{this.writing=false}}
    const draft=this.normalize(submitted);this.verify(draft)
    return this.queueDraft(draft)
  }
  releaseDraft():Promise<void>{return this.drafts.release(async()=>{await this.host.clearDraft?.({...this.identity,expectedRevision:this.version})})}
  async save(lines: Elements): Promise<void> {
    if (this.writing||this.drafts.closed) fail('BUSY')
    if (this.locked) fail(this.locked)
    this.writing = true
    try {
      validate(lines)
      const submitted = structuredClone(lines)
      let draft = this.normalize(submitted)
      try { this.verify(draft) }
      catch (error) {
        if (!this.unresolved || !(error instanceof ScriptSessionError) || error.code !== 'INVALID_CHARACTER') throw error
        await this.resolve(this.unresolved, 'check')
        draft = this.normalize(submitted)
        this.verify(draft)
      }
      if (this.unresolved) {
        // Never replay an abandoned draft after the author edits or undoes it.
        const retry = same(this.unresolved.lines, draft)
        await this.resolve(this.unresolved, retry ? 'retry' : 'check')
        if (retry) return
        draft = this.normalize(submitted)
        this.verify(draft)
      }
      if (same(this.saved, draft)) return
      if(this.host.stageDraft){
        this.preparingKeys=new Set(draft.map(line=>line.key))
        try { await this.queueDraft(draft) }
        catch (error) {
          this.abandonLines(draft)
          const reason = error instanceof Error ? error.message : error
          fail(reason === 'INVALID_CHARACTER' ? 'INVALID_CHARACTER' : 'CHECKPOINT_FAILED')
        }
      }
      if (this.version >= Number.MAX_SAFE_INTEGER) fail('REVISION_CONFLICT')
      const commandId = this.newKey()
      if (!id(commandId) || this.commands.has(commandId)) fail('IDEMPOTENCY_KEY_REUSED')
      this.commands.add(commandId)
      draft.forEach((line, i) => {
        const original = submitted[i].sourceKeys
        if (original && line.sourceKeys && line !== submitted[i]) {
          this.aliases.set(line.key, { original, normalized: line.sourceKeys })
        }
      })
      this.pendingKeys = new Set(draft.map(line => line.key))
      this.unresolved = { ...this.identity, expectedRevision: this.version, commandId, lines: draft }
      await this.resolve(this.unresolved, 'write')
    } catch (error) {
      if (error instanceof ScriptSessionError) throw error
      fail('INVALID_SCRIPT')
    } finally {
      if (!this.pending) this.pendingKeys.clear()
      this.preparingKeys.clear()
      this.writing = false
    }
  }

  private async resolve(request: SaveRequest, mode: 'write' | 'retry' | 'check') {
    if (mode === 'check' && !this.host.checkReceipt) fail('RECEIPT_UNAVAILABLE')
    let receipt: SaveReceipt | null
    try {
      // Do not let a host adapter mutate the copy used for a future replay.
      const copy = structuredClone(request)
      receipt = mode === 'check' ? await this.host.checkReceipt!(copy) : await this.host.save(copy)
    } catch (error) {
      const reason = error instanceof Error ? error.message : error
      const conflict = reason === 'REVISION_CONFLICT' || reason === 'IDEMPOTENCY_KEY_REUSED'
      const denied = reason === 'COMMAND_PERMISSION_DENIED'
      const invalidCast = reason === 'INVALID_CHARACTER'
      const refused = denied || invalidCast || reason === 'PROJECT_BUSY' || reason === 'MIGRATION_SQL_FAILED' ||
        reason === 'COMMAND_INVALID' || reason === 'TARGET_NOT_FOUND'
      // A rejection on retry cannot establish that the first write failed.
      if (mode === 'write' && refused) this.notCommitted(request)
      if (conflict) {
        if (mode === 'write') this.unresolved = undefined
        this.locked = reason
        fail(reason)
      }
      if (denied) fail('COMMAND_PERMISSION_DENIED')
      if (invalidCast && mode === 'write') fail('INVALID_CHARACTER')
      if (mode === 'check') fail('RECEIPT_UNAVAILABLE')
      fail(this.pending ? 'COMMIT_UNKNOWN' : 'SAVE_FAILED')
    }
    if (mode === 'check' && receipt === null) {
      this.notCommitted(request)
      return
    }
    if (!receipt || receipt.kind !== 'screenplay' || receipt.projectId !== request.projectId ||
        receipt.workId !== request.workId || receipt.documentId !== request.documentId ||
        receipt.commandId !== request.commandId || receipt.revision !== request.expectedRevision + 1) {
      fail('INVALID_RECEIPT')
    }
    this.version = receipt.revision
    this.saved = request.lines
    this.remember(this.saved)
    this.unresolved = undefined
  }
}
