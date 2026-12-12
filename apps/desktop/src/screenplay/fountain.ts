import { isDialogue, speakerText, voiceSuffix } from './model'
import type { Element, Elements, Kind, NewKey, SceneDetails, Speech } from './model'

// https://fountain.io/syntax/ — exchange display text only. A name in a file
// is never evidence that the speaker is an existing project character.
const scenePrefix = /^(INT\.?\/EXT|I\/E|INT|EXT|EST)(?:\.| )/i
const forcedScene = /^\.[\p{L}\p{N}]/u
const sceneNumber = / #([a-zA-Z0-9.-]+)#$/
const numberOnly = /^[a-zA-Z0-9.-]+$/
const settings = { interior: 'INT.', exterior: 'EXT.', both: 'INT./EXT.' }
const titleField = /^(?:title|credit|authors?|source|contact|draft date|copyright|notes):/i
const breaks = /(\r\n?|\n)/
const stripIndent = (text: string) => text.replace(/^[ \t]+/, '')
type Warn = (message: string) => void

// A line containing two spaces is *not* a paragraph break in dialogue.
// Leave original line endings inside each paragraph. Never interpret a scene
// or character inside a boneyard spanning multiple paragraphs.
function* paragraphs(source: string) {
  const parts = source.split(breaks)
  let hidden = false
  let start = 0
  for (let i = 0; i < parts.length; i += 2) {
    if (!hidden && parts[i] === '') {
      if (start < i) yield parts.slice(start, i - 1).join('')
      else if (i < parts.length - 1) yield ''
      start = i + 2
      continue
    }
    for (let at = 0; at < parts[i].length;) {
      const index = parts[i].indexOf(hidden ? '*/' : '/*', at)
      if (index === -1) break
      hidden = !hidden
      at = index + 2
    }
  }
  if (start < parts.length) yield parts.slice(start).join('')
}

function parseScene(value: string, warn: Warn): Pick<Element, 'scene' | 'text'> {
  const scene: SceneDetails = {}
  // In "INT #1#" the only space is also the scene-number delimiter.
  const prefix = scenePrefix.exec(value)
  const match = sceneNumber.exec(value)
  if (match && /[a-zA-Z0-9]/.test(match[1])) {
    scene.number = match[1]
    value = value.slice(0, match.index)
  } else if (value.endsWith('#')) {
    warn('无法确认的场号保留在标题中。')
  }
  if (!prefix) return { text: value.slice(1), scene }
  const type = prefix[1].toUpperCase()
  if (type === 'EST') {
    warn('EST. 标题按原文保留，请核对内外景。')
    return { text: value, scene }
  }
  scene.setting = type === 'INT' ? 'interior' : type === 'EXT' ? 'exterior' : 'both'
  const body = stripIndent(value.slice(prefix[0].length))
  const split = body.lastIndexOf(' - ')
  if (split >= 0) {
    scene.location = body.slice(0, split)
    scene.time = body.slice(split + 3)
  } else if (body.startsWith('- ')) {
    scene.time = body.slice(2)
  } else if (body) {
    scene.location = body
  }
  return { text: '', scene }
}

function unwrap(value: string) {
  return (value.startsWith('(') && value.endsWith(')')) ||
    (value.startsWith('（') && value.endsWith('）')) ? value.slice(1, -1) : undefined
}

function extension(value: string) {
  const open = Math.max(value.lastIndexOf('('), value.lastIndexOf('（'))
  const suffix = open > 0 ? unwrap(value.slice(open)) : undefined
  return suffix ? { name: value.slice(0, open).trimEnd(), suffix } : { name: value }
}

function cueInfo(value: string, hasBody: boolean) {
  const forced = value.startsWith('@')
  if (!forced && !hasBody) return
  let { name, suffix } = extension((forced ? value.slice(1) : value).trim())
  const flag = suffix?.replace(/[. \t]/g, '').toUpperCase()
  const kind = flag === 'VO' ? 'voice_over' : flag === 'OS' ? 'off_screen_dialogue' : 'dialogue'
  if (kind !== 'dialogue') ({ name, suffix } = extension(name))
  if (!name || (!forced && (!/\p{Lu}/u.test(name) || name.toUpperCase() !== name))) return
  return { name, delivery: suffix, kind } as const
}

const literalWarning = '暂不支持的 Fountain 标记已按原文保留。注释、隐藏段落等可能在其他软件中隐藏，请核对后再分享。'
const voiceWarning = '独立人物或表演提示缺少对白，其他软件可能按动作显示。'

export function parseFountain(text: string, newKey: NewKey): { lines: Elements; warnings: string[] } {
  const lines: Element[] = []
  const warnings = new Set<string>()
  const warn: Warn = message => warnings.add(message)
  const add = (kind: Kind, value: string, speech?: Speech) => {
    lines.push({ key: newKey(), kind, text: value, ...(speech && { speech }) })
  }
  if (!text.trim()) return { lines, warnings: [] }
  if (text.includes('\r')) warn('保留段内换行。场次与段落之间的分隔符将在导出时统一为 LF。')
  for (const raw of paragraphs(text.replace(/^\uFEFF/, ''))) {
    const parts = raw.split(breaks)
    const head = stripIndent(parts[0])
    const more = parts.length > 1
    if (head.startsWith('!')) {
      if (/\/\*|\*\/|\[\[|\]\]/.test(raw)) warn(literalWarning)
      add('action', raw.replace(/^([ \t]*)!/, '$1'))
      continue
    }
    if (/\/\*|\*\/|\[\[|\]\]/.test(raw) || /^(?:[#=~]|>.*<\s*$)/.test(head) ||
      (!lines.length && titleField.test(head)) || (more && head.trimEnd().endsWith('^'))) {
      warn(literalWarning)
      add('action', raw)
      continue
    }
    if (/[*_]/.test(raw)) warn('强调与下划线标记按原文显示，不转换为富文本。')
    if (forcedScene.test(head) || scenePrefix.test(head)) {
      lines.push({ key: newKey(), kind: 'scene_heading', ...parseScene(head, warn) })
      if (more) {
        warn('部分场景标题下没有空行，紧接的文字按动作保留。')
        add('action', parts.slice(2).join(''))
      }
      continue
    }
    if (!more && ((head.startsWith('>') && head.slice(1).trim()) ||
      (head.endsWith('TO:') && head === head.toUpperCase()))) {
      add('transition', head.startsWith('>') ? head.slice(1) : head)
      continue
    }
    const cue = cueInfo(head, more)
    if (!cue || head.startsWith('>')) {
      if (/^[@.>]\s*$/.test(head) || head.startsWith('>')) warn('不完整的格式标记按动作保留。')
      add('action', raw)
      continue
    }
    const hasSpeech = more && parts.some((part, i) => i > 0 && i % 2 === 0 && unwrap(stripIndent(part)) === undefined)
    if (!hasSpeech) warn(voiceWarning)
    // With no spoken text, retain a voice extension on the cue itself.
    if (!hasSpeech && cue.kind !== 'dialogue') {
      add('character_cue', head.replace(/^@/, ''))
    } else {
      add('character_cue', cue.name, cue.delivery ? { delivery: cue.delivery } : undefined)
    }
    let spoken: string[] = []
    const finish = () => {
      if (spoken.length) add(cue.kind, spoken.join(''), { characterNameSnapshot: cue.name })
      spoken = []
    }
    for (let i = 2; i < parts.length; i += 2) {
      const value = stripIndent(parts[i])
      const direction = unwrap(value)
      if (direction !== undefined) {
        finish()
        add('parenthetical', direction)
      } else {
        if (spoken.length) spoken.push(parts[i - 1])
        spoken.push(value)
      }
    }
    finish()
  }
  return { lines, warnings: [...warnings] }
}

function sceneLine(element: Element, warn: Warn) {
  const { setting, location, time, number } = element.scene ?? {}
  const title = [location, element.text].filter(Boolean).join(' · ')
  if ((setting && element.text) || (!setting && (location || time))) {
    warn('自定义标题与场景字段合并为一行，重新导入时请核对地点与时段。')
  }
  const body = title + (time ? (title ? ' - ' : '- ') + time : '')
  if (number && (!numberOnly.test(number) || !/[a-zA-Z0-9]/.test(number))) {
    warn('非标准场号会作为标题文字保留。')
  }
  const value = (setting ? settings[setting] + (body ? ' ' : '') : '.') + body + (number ? ' #' + number + '#' : '')
  if ((!setting && !forcedScene.test(value)) || /[\r\n]/.test(value)) {
    warn('空白、多行或特殊字符开头的标题无法用标准场景表示，已按动作保留。')
    return actionText(value, warn)
  }
  if (!number && sceneNumber.test(body)) warn('标题末尾的 #…# 可能被识别为场号。')
  return value
}

function wrap(value: string) {
  return unwrap(value) === undefined ? '(' + value + ')' : value
}

function dialogueText(value: string, warn: Warn) {
  const parts = value.split(breaks)
  for (let i = 0; i < parts.length; i += 2) {
    if (parts[i] === '') parts[i] = '  '
    else if (stripIndent(parts[i]) !== parts[i] || unwrap(parts[i]) !== undefined) {
      warn('对白缩进或整行括号可能被其他软件识别为排版或表演提示。')
    }
  }
  return parts.join('')
}

function actionText(value: string, warn: Warn) {
  if (!value || value.includes('/*')) return '!' + value
  // A multiline action may contain a second paragraph that looks exactly like
  // a scene or speaker. Force *each* paragraph, including after CRLF breaks.
  const parts = value.split(breaks)
  let force = true
  for (let i = 0; i < parts.length; i += 2) {
    const empty = parts[i] === ''
    if (empty) warn('带空行的动作可能拆分为多个段落。')
    else if (force) parts[i] = '!' + parts[i]
    force = empty
  }
  return parts.join('')
}

interface Cue {
  name: string
  id?: string
  delivery?: string
  kind?: Kind
  body: string[]
}

export function toFountain(lines: Elements): { text: string; warnings: string[] } {
  const warnings = new Set<string>()
  const warn: Warn = message => warnings.add(message)
  const blocks: string[] = []
  let cue: Cue | undefined
  const finish = () => {
    if (!cue) return
    if (!cue.kind) warn(voiceWarning)
    const delivery = cue.delivery ? ' ' + wrap(cue.delivery) : ''
    const label = '@' + cue.name + delivery + voiceSuffix(cue.kind ?? 'dialogue')
    if (/[\r\n]/.test(label) || label.endsWith('^') || extension(cue.name).suffix ||
      (cue.delivery && /^(VO|OS)$/i.test(cue.delivery.replace(/[. \t()（）]/g, '')))) {
      warn('人物名称或声音标记可能产生歧义，请核对导出的对白。')
    }
    blocks.push([label, ...cue.body].join('\n'))
    cue = undefined
  }
  for (const line of lines) {
    const { kind, text, speech } = line
    if (line.readOnly || line.sourceKeys?.length || speech?.characterId) {
      warn('仅导出可见文字。人物关联、来源与引用权限不会写进 Fountain 文件。')
    }
    if (/\/\*|\*\/|\[\[|\]\]|[*_]/.test(text)) warn(literalWarning)
    if (speech?.dialogueType && speech.dialogueType !== 'normal' &&
      !(speech.dialogueType === 'voice_over' && kind === 'voice_over')) {
      warn('特殊对白类别无法完整还原，请在重新导入后核对。')
    }
    if (kind === 'parenthetical' && cue) {
      cue.body.push(wrap(text))
      continue
    }
    if (isDialogue(kind)) {
      const mode = kind === 'dialogue' && speech?.dialogueType === 'voice_over' ? 'voice_over' : kind
      const differentId = !!(speech?.characterId && cue?.id && speech.characterId !== cue.id)
      let name: string = speakerText(line) || (!differentId && cue?.name) || ''
      if (!name && mode !== 'dialogue' && !speech?.characterId) {
        name = mode === 'voice_over' ? '画外音' : '画外对白'
        warn('未署名的画外声音使用类型名称作为人物行，未绑定人物。')
      }
      const sameSpeaker: boolean = !differentId && cue?.name === name
      const delivery: string | undefined = speech?.delivery || (sameSpeaker ? cue?.delivery : undefined)
      if (cue && (!sameSpeaker || (cue.kind && cue.kind !== mode) ||
        ((cue.kind || cue.delivery) && delivery !== cue.delivery))) {
        finish()
      }
      if (name) {
        if (!cue) {
          warn('已根据对白的姓名快照或声音变化补写独立人物行。')
          cue = { name, body: [] }
        }
        cue.id ??= speech?.characterId
        cue.delivery = delivery
        cue.kind = mode
        if (speech?.parenthetical) {
          warn('对白内的表演提示将作为独立括注行导出。')
          cue.body.push(wrap(speech.parenthetical))
        } else if (cue.body.length && unwrap(cue.body[cue.body.length - 1]) === undefined) {
          warn('同一人物的连续对白会按一个含换行的段落导出。')
        }
        cue.body.push(dialogueText(text, warn))
        continue
      }
    }
    finish()
    if (kind === 'character_cue' && speakerText(line).trim()) {
      cue = { name: speakerText(line), id: speech?.characterId, delivery: speech?.delivery, body: [] }
      if (speech?.parenthetical) {
        warn('人物行内的表演提示将作为独立括注行导出。')
        cue.body.push(wrap(speech.parenthetical))
      }
    } else if (kind === 'scene_heading') {
      blocks.push(sceneLine(line, warn))
    } else if (kind === 'transition' && text.trim() && !text.trimEnd().endsWith('<') && !/[\r\n]/.test(text)) {
      blocks.push('>' + text)
    } else {
      if (kind !== 'action') warn('缺少人物的对白、孤立提示或特殊格式无法可靠归类，已按动作保留。')
      const body = [speech?.delivery, speech?.parenthetical, text].filter(Boolean).join('\n')
      blocks.push(actionText(body, warn))
    }
  }
  finish()
  return { text: blocks.join('\n\n'), warnings: [...warnings] }
}
