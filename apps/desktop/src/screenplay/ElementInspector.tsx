import type { ReactNode } from 'react'
import { editorText, applyEditorChange } from '../lineEndings'
import { characterChoices, linkCharacter, sceneDetail, speechDetail } from './details'
import {
  dialogueLabels, hasSpeaker, isDialogue, kindLabels, settingLabels, speakerText,
  type CharacterOption, type Element,
} from './model'
import './details.css'

type Props = {
  line: Element
  characters: readonly CharacterOption[]
  onChange: (line: Element) => void
  disabled: boolean
  children?: ReactNode
}

type TextFieldProps = {
  field: string
  label: string
  value?: string
  placeholder?: string
  update: (text: string) => void
}

// A single-line input would silently discard any existing line breaks on edit.
function TextField({ field, label, value = '', placeholder, update }: TextFieldProps) {
  return <label>{label}
    {/[\r\n]/.test(value)
      ? <textarea data-sp-property={field} rows={3} value={editorText(value)} onChange={e => update(applyEditorChange(value, e.currentTarget.value))}/>
      : <input data-sp-property={field} value={value} placeholder={placeholder} onChange={e => update(e.currentTarget.value)}/>}
  </label>
}

function SceneFields({ line, onChange }: Pick<Props, 'line' | 'onChange'>) {
  const scene = line.scene
  return <>
    <div className="sp-details-row">
      <TextField field="scene/number" label="场号" value={scene?.number} placeholder="自动"
        update={value => onChange(sceneDetail(line, 'number', value))}/>
      <label>内外景
        <select data-sp-property="scene/setting" value={scene?.setting ?? ''} onChange={e => onChange(sceneDetail(line, 'setting', e.currentTarget.value))}>
          <option value="">未定</option>
          {Object.entries(settingLabels).map(([id, label]) => <option key={id} value={id}>{label}</option>)}
        </select>
      </label>
    </div>
    <TextField field="scene/location" label="地点" value={scene?.location} update={value => onChange(sceneDetail(line, 'location', value))}/>
    <TextField field="scene/time" label="时段" value={scene?.time} update={value => onChange(sceneDetail(line, 'time', value))}/>
    <p>场号留空时按场次顺序编号。</p>
  </>
}

function SpeakerFields({ line, characters, onChange }: Omit<Props, 'disabled'>) {
  const speech = line.speech
  const id = speech?.characterId
  const choices = characterChoices(characters)
  const linked = choices.find(option => option.id === id)
  const name = speakerText(line)
  const snapshot = speech?.characterNameSnapshot
  const anonymous = isDialogue(line.kind) && speech?.dialogueType === 'anonymous'
  const renamed = linked && (name !== linked.name || snapshot !== linked.name)
  return <>
    <label>关联人物
      <select aria-label="关联人物" value={linked?.id ?? ''} disabled={anonymous || !choices.length}
        onChange={e => onChange(linkCharacter(line, characters, e.currentTarget.value))}>
        <option value="" disabled>{id ? '原档案不可用' : '未关联'}</option>
        {choices.map(choice => <option key={choice.id} value={choice.id}>{choice.label}</option>)}
      </select>
    </label>
    {anonymous
      ? <p>本段不显示署名。切回其他对白类型可继续编辑原有的台本名。</p>
      : <TextField field="speech/characterNameSnapshot" label="台本名" value={name}
          update={value => onChange(speechDetail(line, 'characterNameSnapshot', value))}/>}
    {!anonymous && snapshot && snapshot !== name && <p>保留的人物名为「{snapshot}」。</p>}
    {id && !linked && <p className="sp-details-warning">找不到唯一对应的人物档案，已保留原关联。</p>}
    {!anonymous && linked && renamed && <p>档案名为「{linked.name}」。台本名可单独修改。</p>}
    {id && <div className="sp-details-controls">
      {!anonymous && linked && renamed && <button type="button" onClick={() => onChange(linkCharacter(line, characters, linked.id))}>采用档案名</button>}
      <button type="button" onClick={() => onChange(linkCharacter(line, characters, null))}>解除关联</button>
    </div>}
    {!anonymous && !id && <p>{choices.length ? '填写台本名不会自动关联同名人物。' : '暂无可关联的档案，可直接填写台本名。'}</p>}
    {isDialogue(line.kind) && <>
      <label>对白类型
        <select data-sp-property="speech/dialogueType" value={speech?.dialogueType ?? ''}
          onChange={e => onChange(speechDetail(line, 'dialogueType', e.currentTarget.value))}>
          <option value="">默认</option>
          {Object.entries(dialogueLabels).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
        </select>
      </label>
      <TextField field="speech/delivery" label="说话方式" value={speech?.delivery}
        update={value => onChange(speechDetail(line, 'delivery', value))}/>
      <TextField field="speech/parenthetical" label="表演提示" value={speech?.parenthetical}
        update={value => onChange(speechDetail(line, 'parenthetical', value))}/>
    </>}
  </>
}

function characterCount(text: string) {
  let count = 0
  for (let i = 0; i < text.length; i++, count++) {
    if (text.codePointAt(i)! > 0xffff) i++
  }
  return count
}

export function ElementInspector({ line, characters, disabled, onChange, children }: Props) {
  const locked = disabled || !!line.readOnly
  function update(next: Element) {
    if (!locked && next !== line) onChange(next)
  }
  const speaker = hasSpeaker(line.kind)
  return <aside className="sp-details-panel" aria-label="元素属性">
    <div className="sp-details-heading"><strong>{kindLabels[line.kind]}</strong>{line.readOnly && <span>只读</span>}</div>
    <fieldset key={line.key} disabled={locked} className="sp-details-fields">
      {line.kind === 'scene_heading' ? <SceneFields line={line} onChange={update}/>
        : speaker ? <SpeakerFields line={line} characters={characters} onChange={update}/>
        : <p>本段共 {characterCount(line.text)} 个字符，含空白。</p>}
    </fieldset>
    {children}
  </aside>
}
