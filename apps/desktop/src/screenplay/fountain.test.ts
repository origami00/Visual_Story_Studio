import { describe, expect, it } from 'vitest'
import { parseFountain, toFountain } from './fountain'
import type { Element, Elements } from './model'

function parse(source: string) {
  let n = 0
  return parseFountain(source, () => 'view-' + ++n)
}

function summary(lines: Elements) {
  return lines.map(({ kind, text }) => [kind, text])
}

describe('Fountain import', () => {
  it('distinguishes scene details, a forced heading, a cue and two voice modes', () => {
    const result = parse(
      '\uFEFFint. 天桥 - 等车处 - 傍晚 #A-7.1#\n\n' +
      '车灯掠过。\n\n@陆晓 (V.O.)\n(小声)\n听见了吗？\n\n' +
      '.回忆片段 #8b#\n\n\tMOTHER (O. S.)\n没有。\n\nCUT TO:\n',
    )
    expect(result.warnings).toEqual([])
    expect(summary(result.lines)).toEqual([
      ['scene_heading', ''], ['action', '车灯掠过。'], ['character_cue', '陆晓'],
      ['parenthetical', '小声'], ['voice_over', '听见了吗？'], ['scene_heading', '回忆片段'],
      ['character_cue', 'MOTHER'], ['off_screen_dialogue', '没有。'], ['transition', 'CUT TO:'],
    ])
    expect(result.lines[0].scene).toEqual({ setting: 'interior', location: '天桥 - 等车处', time: '傍晚', number: 'A-7.1' })
    expect(result.lines[4].speech?.characterNameSnapshot).toBe('陆晓')
    expect(result.lines[5].scene).toEqual({ number: '8b' })
    expect(new Set(result.lines.map(e => e.key)).size).toBe(result.lines.length)
    const roundtrip = parse(toFountain(result.lines).text)
    expect(roundtrip.lines).toEqual(result.lines)
  })

  it('respects natural cue rules, forced action and transition markers', () => {
    const source = '123\n普通动作\n\n...灯光亮起\n\n!EXIT\nNOW\n\nCUT TO: \n\n' +
      'R2D2 (on radio)\n来电。\n\n@MiChael\n你好\n\n>转黑'
    const { lines } = parse(source)
    expect(summary(lines)).toEqual([
      ['action', '123\n普通动作'], ['action', '...灯光亮起'], ['action', 'EXIT\nNOW'], ['action', 'CUT TO: '],
      ['character_cue', 'R2D2'], ['dialogue', '来电。'], ['character_cue', 'MiChael'],
      ['dialogue', '你好'], ['transition', '转黑'],
    ])
    expect(lines[4].speech?.delivery).toBe('on radio')
    expect(parse(toFountain(lines).text).lines).toEqual(lines)
  })

  it.each(['INT./EXT.', 'int/ext.', 'I/E.'])('accepts mixed settings %s', prefix => {
    const { lines } = parse(prefix + ' TRAIN - NIGHT\n\nEXT. GARDEN - DAY')
    expect(lines.map(line => line.scene?.setting)).toEqual(['both', 'exterior'])
  })

  it('retains an assigned number on an unfinished heading without a location', () => {
    const { lines } = parse('INT #1#\n\nEXT #A#\n\nINT./EXT #5-7#\n\nI/E #9#')
    expect(lines.map(e => e.scene?.setting)).toEqual(['interior', 'exterior', 'both', 'both'])
    expect(lines.map(e => e.scene?.number)).toEqual(['1', 'A', '5-7', '9'])
    expect(parse(toFountain(lines).text).lines).toEqual(lines)
  })

  it('keeps mixed internal line breaks and the two-space dialogue blank', () => {
    const { lines } = parse('\t第一段。\r\n  演员进场。\r下一行\n\n@江河\r\n𠮷\r\n  \n第二句。\r（叹气）\r\n尾声。')
    expect(summary(lines)).toEqual([
      ['action', '\t第一段。\r\n  演员进场。\r下一行'], ['character_cue', '江河'],
      ['dialogue', '𠮷\r\n\n第二句。'], ['parenthetical', '叹气'], ['dialogue', '尾声。'],
    ])
    expect(parse(toFountain(lines).text).lines).toEqual(lines)
  })

  it('does not mistake sections, hidden text, title page or dual dialogue for editable cues', () => {
    const blocks = [
      'Title: 雾\nAuthor: 无名', '# 提要', '= 清晨', '===', '>结束<', '~一支歌',
      '/*\r\n@夜行人\r\n藏起的话。\r\n\r\nEXT. 老街\r\n*/', '[[原始注释]]', '@洪 ^\n同时开口。',
    ]
    const { lines, warnings } = parse(blocks.join('\n\n'))
    expect(lines.every(e => e.kind === 'action')).toBe(true)
    expect(lines.map(e => e.text)).toEqual(blocks)
    expect(warnings.length).toBeGreaterThan(0)
    expect(parse(toFountain(lines).text).lines).toEqual(lines)
  })

  it('keeps malformed structures visible, even across an unclosed boneyard', () => {
    const { lines, warnings } = parse('@\n\n.\n\n>\n\n/*丢失的右括号\n\n.旧场\n\n@陌生人\n回声')
    expect(lines.map(e => e.text)).toEqual(['@', '.', '>', '/*丢失的右括号\n\n.旧场\n\n@陌生人\n回声'])
    expect(warnings.length).toBeGreaterThan(0)
    expect(parse(' \r\n\t \n').lines).toEqual([])
    expect(parse('').lines).toEqual([])
  })

  it('retains a standalone character extension when the dialogue is unfinished', () => {
    const first = parse('@李沐 (V.O.)')
    expect(first.warnings.length).toBeGreaterThan(0)
    expect(toFountain(first.lines).text).toContain('李沐 (V.O.)')
  })
})

describe('Fountain export', () => {
  it.each([
    { dialogueType: 'anonymous' as const },
    { dialogueType: 'anonymous' as const, characterNameSnapshot: '甲', characterId: 'hidden-A' },
    { characterId: 'hidden-B' },
    { characterNameSnapshot: '  ' },
  ])('never borrows the previous cue for an anonymous or unresolved speaker %o', speech => {
    const result = toFountain([
      { key: 'cue', kind: 'character_cue', text: '甲', speech: { delivery: '小声' } },
      { key: 'd', kind: 'dialogue', text: '谁在那里？', speech },
    ])
    expect(result.text).not.toContain('hidden-')
    expect(result.warnings.join('')).toContain('人物')
    const last = parse(result.text).lines.at(-1)
    expect(last).toMatchObject({ kind: 'action', text: '谁在那里？' })
    expect(last?.speech).toBeUndefined()
    expect(result.text.match(/小声/g)).toHaveLength(1)
  })

  it('keeps the name snapshot of a line even if its linked character has since been renamed', () => {
    const id = 'hidden-id'
    const result = toFountain([
      { key: 'c', kind: 'character_cue', text: '新名', speech: { characterId: id, delivery: '低声' } },
      { key: 'd', kind: 'dialogue', text: '按当时姓名。', speech: { characterId: id, characterNameSnapshot: '旧名' } },
      { key: 'e', kind: 'voice_over', text: '同一人物。', speech: { characterId: id } },
    ])
    expect(result.text).not.toContain(id)
    expect(result.text.match(/低声/g)).toHaveLength(1)
    const speeches = parse(result.text).lines.filter(l => l.kind === 'dialogue' || l.kind === 'voice_over')
    expect(speeches.map(l => l.speech?.characterNameSnapshot)).toEqual(['旧名', '旧名'])
    expect(speeches.every(l => l.speech?.characterId === undefined)).toBe(true)
  })

  it('does not fold an empty spoken line into the next speech or consume it as a direction', () => {
    const result = toFountain([
      { key: 'c', kind: 'character_cue', text: '甲' },
      { key: 'd', kind: 'dialogue', text: '' },
      { key: 'e', kind: 'dialogue', text: '出发。' },
      { key: 'f', kind: 'dialogue', text: '' },
      { key: 'g', kind: 'dialogue', text: '', speech: { dialogueType: 'anonymous', parenthetical: '吸气' } },
    ])
    const lines = parse(result.text).lines
    expect(lines.filter(l => l.kind === 'dialogue').map(l => l.text)).toEqual(['', '出发。', ''])
    expect(lines.at(-1)).toMatchObject({ kind: 'action', text: '' })
    expect(result.text).toContain('吸气')
  })

  it('emits adjacent duplicate metadata once, respects authored repeats and keeps hidden notes literal', () => {
    const hidden = '/*\n\n@另一位\n秘密台词\n\n*/'
    const result = toFountain([
      { key: 'cue', kind: 'character_cue', text: '甲', speech: { parenthetical: '沉默' } },
      { key: 'a', kind: 'parenthetical', text: '沉默' },
      { key: 'b', kind: 'parenthetical', text: '沉默' },
      { key: 'c', kind: 'dialogue', text: '见过。', speech: { parenthetical: '（沉默）' } },
      { key: 'd', kind: 'action', text: '[[内部备注]]' },
      { key: 'e', kind: 'action', text: hidden },
    ])
    expect(result.text.match(/沉默/g)).toHaveLength(2)
    expect(result.text).toContain('\n\n[[内部备注]]\n\n' + hidden)
    expect(result.text.match(/秘密台词/g)).toHaveLength(1)
    expect(result.warnings.join('')).not.toMatch(/内部备注|秘密台词/)
    expect(parse(result.text).lines.at(-1)).toMatchObject({ kind: 'action', text: hidden })
  })

  it('writes only display text and never binds two characters called 严宁', () => {
    const lines: Elements = ['hidden-A', 'hidden-B'].map(id => ({
      key: 'internal-' + id, sourceKeys: ['private-key'], readOnly: true,
      kind: 'dialogue', speech: { characterId: id, characterNameSnapshot: '严宁' }, text: '到。',
    }))
    const { text, warnings } = toFountain(lines)
    expect(text.match(/@严宁/g)).toHaveLength(2)
    expect(JSON.stringify({ text, warnings })).not.toMatch(/hidden|internal|private|readOnly/)
    expect(warnings.length).toBeGreaterThan(0)
    const reimport = parse(text).lines
    expect(reimport.filter(e => e.kind === 'dialogue')).toHaveLength(2)
    for (const line of reimport) {
      expect(line.speech?.characterId).toBeUndefined()
      expect(line.sourceKeys).toBeUndefined()
      expect(line.readOnly).toBeUndefined()
    }
  })

  it('starts a new cue on a voice change and projects inline performance notes', () => {
    const { text, warnings } = toFountain([
      { key: 'a', kind: 'character_cue', text: '丁兰' },
      { key: 'b', kind: 'dialogue', text: '一，二。' },
      { key: 'c', kind: 'off_screen_dialogue', text: '三！', speech: { parenthetical: '压低声音' } },
      { key: 'd', kind: 'voice_over', text: '四。' },
    ])
    expect(text).toContain('@丁兰 (O.S.)\n(压低声音)\n三！')
    expect(text).toContain('@丁兰 (V.O.)\n四。')
    expect(warnings.length).toBeGreaterThan(0)
    expect(parse(text).lines.map(e => e.kind)).toEqual([
      'character_cue', 'dialogue', 'character_cue', 'parenthetical', 'off_screen_dialogue',
      'character_cue', 'voice_over',
    ])
  })

  it('forces ambiguous action without changing non-Latin letters, punctuation or spacing', () => {
    const texts = ['@佑', '!叹号', 'INT. 门厅 - 黄昏', '>转黑', 'CUT TO:', 'SIREN\n关灯。', '𠮷、👩‍💻 e\u0301   ']
    const lines = texts.map((text, i): Element => ({ key: String(i), text, kind: 'action' }))
    const { text } = toFountain(lines)
    expect(parse(text).lines.map(line => line.text)).toEqual(texts)
    expect(parse(text).lines.every(e => e.kind === 'action')).toBe(true)
    expect(toFountain([]).text).toBe('')
  })

  it('protects the next action paragraph and does not mistake CRLF for an empty line', () => {
    const action = (text: string) => toFountain([{ key: 'k', kind: 'action', text }])
    expect(action('第一次。\r\n第二次。').warnings).toEqual([])
    const result = action('第一次。\r\n\r\n.第二次\r\n\r\n@演员\r\n这也是动作。')
    expect(result.warnings.length).toBeGreaterThan(0)
    expect(summary(parse(result.text).lines)).toEqual([
      ['action', '第一次。'], ['action', '.第二次'], ['action', '@演员\r\n这也是动作。'],
    ])
  })

  it('keeps voices distinct without exposing identity or assigning an earlier name to another ID', () => {
    const { text, warnings } = toFountain([
      { key: 'k', kind: 'voice_over', text: '第一句' },
      { key: 'a', kind: 'character_cue', text: '小刘', speech: { characterId: 'hidden-A', delivery: '电话' } },
      { key: 'b', kind: 'dialogue', text: '你好', speech: { characterId: 'hidden-A' } },
      { key: 'c', kind: 'dialogue', text: '另一位', speech: { characterId: 'hidden-B' } },
      { key: 'd', kind: 'dialogue', text: '第三位', speech: { characterNameSnapshot: '老郑' } },
    ])
    expect(warnings.length).toBeGreaterThan(0)
    expect(text).not.toContain('hidden-')
    const { lines } = parse(text)
    expect(lines.find(l => l.text === '第一句')?.kind).toBe('voice_over')
    expect(lines.find(l => l.text === '另一位')?.speech).toBeUndefined()
    expect(lines.find(l => l.text === '老郑')?.speech?.delivery).toBeUndefined()
  })

  it('reports flattening instead of silently discarding custom data or orphan text', () => {
    const { text, warnings } = toFountain([
      { key: 'a', kind: 'scene_heading', text: '追车', scene: { location: '北桥', time: '夜', number: '甲' } },
      { key: 'b', kind: 'dialogue', text: '保留这句话。', speech: { dialogueType: 'group' } },
      { key: 'c', kind: 'parenthetical', text: '停顿' },
    ])
    for (const original of ['追车', '北桥', '夜', '甲', '保留这句话。', '停顿']) expect(text).toContain(original)
    expect(warnings.length).toBeGreaterThan(0)
    expect(new Set(warnings).size).toBe(warnings.length)
  })
})
