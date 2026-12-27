import { describe, expect, it } from 'vitest'
import type { Project } from '../native'
import type { ScriptSnapshot } from '../screenplay/session'
import { sameSearchHit, type SearchNavigationTarget } from './navigation'
import { screenplayLocation } from './screenplayLocation'

const script: ScriptSnapshot = {
  projectId: 'project', workId: 'work', documentId: 'doc', kind: 'screenplay', title: '剧本标题', revision: 4,
  lines: [
    { key: 'first', kind: 'action', text: '🌊\r\n岸边' },
    { key: 'last', kind: 'dialogue', text: '🌊\r\n岸边', speech: { characterNameSnapshot: '小渔', delivery: '轻声\r\n细语' } },
  ],
}
const project: Project = { id: 'project', title: '合成', path: '', works: [], scripts: [
  { kind: 'screenplay', workId: 'work', documentId: 'doc', title: '剧本标题' },
] }
const target: SearchNavigationTarget = {
  id: 'item', kind: 'text', projectId: 'project', occurrence: null, revision: 4, sha256: 'hash', uri: 'uri',
  context: { workId: 'work', documentId: 'doc', documentRevision: 4, chapterId: 'item',
    blockId: 'block', blockRevision: 1, screenplayKey: 'last' },
  selection: { field: 'text', start: 3, end: 5, text: '岸边' },
}

describe('search links into saved screenplays', () => {
  it('locates only the exact occurrence, including a node-backed element', () => {
    for (const extra of [{}, { nodeId: 'node', variantId: 'variant' }]) {
      expect(screenplayLocation(project, { ...target, context: { ...target.context, ...extra } }, script))
        .toEqual({ kind: 'line', key: 'last', field: 'text', range: { start: 3, end: 5 } })
    }
  })
  it('checks LF offsets within one authored field, without serializing or changing the script', () => {
    const selection = { field: 'speech/delivery', start: 3, end: 5, text: '细语' }
    expect(screenplayLocation(project, { ...target, selection }, script))
      .toEqual({ kind: 'line', key: 'last', field: selection.field, range: { start: 3, end: 5 } })
    expect(script.lines[1].speech?.delivery).toBe('轻声\r\n细语')
    expect(() => screenplayLocation(project, { ...target, selection: { ...selection, end: 10 } }, script)).toThrow()
  })
  it('checks a displayed paragraph against the key even when the text is identical', () => {
    const locate = (screenplayParagraph: number) => screenplayLocation(project, {
      ...target, context: { ...target.context, screenplayParagraph },
    }, script)
    expect(locate(2)).toMatchObject({ key: 'last' })
    for (const wrong of [0, 1, 2.5, 3]) expect(() => locate(wrong)).toThrow()
  })
  it('separates document references from exact title matches', () => {
    const doc = { ...target, id: 'doc', kind: 'document' as const, selection: null,
      context: { workId: 'work', documentId: 'doc', documentRevision: 4 } }
    expect(screenplayLocation(project, doc, script)).toEqual({ kind: 'title', range: null })
    const match = { ...doc, selection: { field: 'title', start: 2, end: 4, text: '标题' } }
    expect(screenplayLocation(project, match, script)).toEqual({ kind: 'title', range: { start: 2, end: 4 } })
    expect(() => screenplayLocation(project, { ...match, id: 'other' }, script)).toThrow()
  })
  it('refuses scope drift, unavailable keys, and ambiguous duplicate keys', () => {
    for (const change of [{ screenplayKey: null }, { screenplayKey: 'unknown' }, { documentId: 'wrong' },
      { variantId: 'missingNode' }, { workId: 'wrong' }, { chapterId: 'other' }, { documentRevision: 5 }, { blockId: null }]) {
      expect(() => screenplayLocation(project, { ...target, context: { ...target.context, ...change } }, script)).toThrow()
    }
    for (const change of [{ revision: 3 }, { workId: 'wrong' }, { title: '新标题' }, { projectId: 'different' },
      { lines: [script.lines[1], script.lines[1]] }]) {
      expect(() => screenplayLocation(project, target, { ...script, ...change })).toThrow()
    }
  })
  it('keeps hidden author names and unsupported metadata out of the field locator', () => {
    const hidden: ScriptSnapshot = { ...script, lines: [{ ...script.lines[1], speech: {
      characterNameSnapshot: '小渔', dialogueType: 'anonymous' } }] }
    for (const field of ['speech/characterNameSnapshot', 'speech/characterId', 'scene/number', '__proto__']) {
      const selection = { field, start: 0, end: 2, text: '小渔' }
      expect(() => screenplayLocation(project, { ...target, selection }, hidden)).toThrow()
    }
  })
  it('also compares the query span when rechecking an unchanged record digest', () => {
    expect(sameSearchHit(target, structuredClone(target))).toBe(true)
    for (const change of [{ start: 0 }, { end: 6 }, { field: 'speech/delivery' }, { text: '替换' }]) {
      expect(sameSearchHit(target, { ...target, selection: { ...target.selection!, ...change } })).toBe(false)
    }
  })
})
