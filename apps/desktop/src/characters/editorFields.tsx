import { useState } from 'react'
import { applyEditorChange, editorText } from '../lineEndings'
import { canonicalFields, localFields } from './commands'
import { requireValue, traits, workLink, type Directory } from './directory'
import { profileLabels, type CharacterEdit, type Profile, type WorkFields } from './types'

export type Intent =
  | { type: 'saveCharacter'; id: string | null }
  | { type: 'assignWork'; id: string; workId?: string }
  | { type: 'leaveWork'; id: string; linkId: string }
  | { type: 'addRelation'; id: string }
  | { type: 'endRelation'; id: string; relationId: string }

export interface Editing { base: Directory; intent: Intent }
export function editTitle(intent: Intent) {
  switch (intent.type) {
    case 'saveCharacter': return intent.id === null ? '新建人物' : '编辑项目档案'
    case 'assignWork': return intent.workId ? '编辑本作设定' : '加入作品'
    case 'leaveWork': return '退出作品'
    case 'addRelation': return '新增关系'
    case 'endRelation': return '结束关系'
  }
}

function read(form: FormData, key: string) {
  const text = form.get(key)
  requireValue(typeof text === 'string', '表单字段不完整。')
  return text
}
function updated(form: FormData, key: string, previous = '') {
  return applyEditorChange(previous, editorText(read(form, key)))
}

function readProfile(form: FormData, previous: Profile): Profile {
  const values: Profile = {}
  for (const trait of traits) {
    const text = updated(form, trait, previous[trait])
    if (text || (previous[trait] === '' && !text)) values[trait] = text
  }
  return values
}

export function editFromForm({ base, intent }: Editing, form: FormData): CharacterEdit {
  const kind = intent.type
  const characterId = intent.id
  if (kind === 'saveCharacter') {
    const fields = characterId ? canonicalFields(base.people.get(characterId)!) : undefined
    return { kind, characterId, fields: {
      name: read(form, 'name'), characterType: read(form, 'characterType'),
      aliases: editorText(read(form, 'aliases')).split('\n').filter(alias => !!alias.trim()),
      description: updated(form, 'description', fields?.description),
      profile: readProfile(form, fields?.profile ?? {}),
    } }
  }
  if (kind === 'assignWork') {
    const workId = read(form, 'work')
    const prior = workLink(base, intent.id, workId)
    requireValue(intent.workId ? intent.workId === workId : !prior?.active, '作品关联已变化，请重新选择。')
    return { kind, characterId: intent.id, workId, fields: {
      displayName: read(form, 'displayName') || null, usageRole: read(form, 'usageRole'),
      roleDescription: updated(form, 'roleDescription', prior?.roleDescription),
      localProfile: readProfile(form, prior?.localProfile ?? {}),
    } }
  }
  if (kind === 'leaveWork') return { kind, characterId: intent.id, linkId: intent.linkId }
  if (kind === 'endRelation')
    return { kind, relationId: intent.relationId, validToEventId: read(form, 'event') }
  const other = read(form, 'person')
  const reverse = read(form, 'direction') === 'in'
  return { kind, fields: {
    sourceCharacterId: reverse ? other : intent.id,
    targetCharacterId: reverse ? intent.id : other,
    relationType: read(form, 'relationType'), description: updated(form, 'description'),
    validFromEventId: read(form, 'event') || null,
  } }
}

function ProfileInputs({ profile, fallback }: { profile: Profile; fallback?: Profile }) {
  return <div className="cast-inputs">{traits.map(trait =>
    <label key={trait}>{profileLabels[trait]}
      <textarea aria-label={profileLabels[trait]} name={trait} rows={2} defaultValue={editorText(profile[trait] ?? '')}
        placeholder={fallback ? fallback[trait] || '沿用项目档案' : undefined}/>
    </label>)}</div>
}
function WorkInputs({ current, fallback }: { current?: WorkFields; fallback: Profile }) {
  return <>
    <div className="cast-inputs">
      <label>本作称谓<input name="displayName" defaultValue={current?.displayName ?? ''} placeholder="沿用项目姓名"/></label>
      <label>角色功能<input name="usageRole" required defaultValue={current?.usageRole ?? ''} placeholder="如 主角、证人、向导"/></label>
    </div>
    <label>在本作中的作用<textarea aria-label="在本作中的作用" name="roleDescription" rows={2} defaultValue={editorText(current?.roleDescription ?? '')}/></label>
    <h3>本作局部设定</h3>
    <p>留空的字段沿用项目档案。保存只影响这部作品。</p>
    <ProfileInputs profile={current?.localProfile ?? {}} fallback={fallback}/>
  </>
}

function Participation({ base, intent }: { base: Directory; intent: Extract<Intent, { type: 'assignWork' }> }) {
  const options = base.data.works.filter(row => !row.archived &&
    (intent.workId ? row.id === intent.workId : !workLink(base, intent.id, row.id)?.active))
  const [id, select] = useState(intent.workId ?? options[0]?.id ?? '')
  const [started, setStarted] = useState(false)
  const prior = workLink(base, intent.id, id)
  return <>
    <input type="hidden" name="work" value={id}/>
    <label>作品<select aria-label="作品" required disabled={started} value={id} onChange={e => select(e.currentTarget.value)}>
      {options.map(row => <option key={row.id} value={row.id}>{row.title}</option>)}
    </select></label>
    {started && options.length > 1 && <p>已锁定本次编辑的作品。请先保存或取消，再切换到其他作品。</p>}
    {prior && !prior.active && <p>该人物曾在本作出场，将恢复原关联并保留原有设定。</p>}
    <div className="cast-work-fields" onChange={() => setStarted(true)}>
      <WorkInputs key={id} current={prior && localFields(prior)} fallback={base.people.get(intent.id)!.profile}/>
    </div>
  </>
}

export function EditorFields({ base, intent }: Editing) {
  const ch = intent.id ? base.people.get(intent.id) : undefined
  if (intent.type === 'saveCharacter') return <>
    <div className="cast-inputs">
      <label>项目姓名<input autoFocus name="name" required defaultValue={ch?.name}/></label>
      <label>人物类型<input name="characterType" required defaultValue={ch?.characterType ?? '人物'}/></label>
    </div>
    <label>别名及称谓<textarea aria-label="别名及称谓" name="aliases" rows={2} defaultValue={ch?.aliases.join('\n')} placeholder="每行一个"/></label>
    <label>人物简介<textarea aria-label="人物简介" name="description" rows={3} defaultValue={editorText(ch?.description ?? '')}/></label>
    <h3>项目档案</h3>
    <p>这些资料由同一项目中的作品共享。作品特有的称谓和细节可在「作品」页单独填写。</p>
    <ProfileInputs profile={ch?.profile ?? {}}/>
  </>
  if (intent.type === 'leaveWork') {
    const link = base.links.get(intent.linkId)!
    return <p>确认让「{ch!.name}」退出《{base.works.get(link.workId)!.title}》？原关联及人物档案会保留。
      后续剧本人选中将不再显示该人物，原有台词和署名保持不变。</p>
  }
  if (intent.type === 'assignWork') return <Participation base={base} intent={intent}/>
  const end = intent.type === 'endRelation'
  const start = intent.type === 'endRelation' && base.relations.get(intent.relationId)?.validFromEventId
  const eventPicker = <label>{end ? '结束事件' : '起始事件'}
    <select name="event" aria-label={end ? '结束事件' : '起始事件'} required={end} defaultValue="">
      <option value="">{end ? '请选择触发事件' : '暂未指定'}</option>
      {base.data.events.filter(row => !row.archived && row.id !== start).map(row => <option key={row.id} value={row.id}>{row.title}</option>)}
    </select>
  </label>
  if (intent.type === 'endRelation') {
    const edge = base.relations.get(intent.relationId)!
    return <>
      <p>{base.captions.get(edge.sourceCharacterId)} → {base.captions.get(edge.targetCharacterId)}　{edge.relationType}</p>
      {eventPicker}
      <p>结束事件只标记此段关系的边界。关系历史和人物档案都会保留。</p>
    </>
  }
  return <>
    <label>方向<select name="direction" aria-label="方向">
      <option value="out">{base.captions.get(ch!.id)} → 对方</option><option value="in">对方 → {base.captions.get(ch!.id)}</option>
    </select></label>
    <label>另一位人物<select name="person" aria-label="另一位人物" required defaultValue="">
      <option value="" disabled>请选择人物</option>
      {base.data.characters.map((row, i) => row.id !== intent.id && !row.archived &&
        <option value={row.id} key={row.id}>{row.name} · {row.characterType} · 档案 {i + 1}</option>)}
    </select></label>
    <label>关系类型<input name="relationType" required placeholder="如 师徒、同事、竞争对手"/></label>
    {eventPicker}
    <label>关系说明<textarea name="description" rows={4}/></label>
  </>
}
