import { describe, expect, it } from 'vitest'
import { addFunction, validate, type EditAction } from '../src/events/EventFields'
import { overviewLayout } from '../src/events/overviewLayout'
import type { EventRelation, StoryEvent } from '../src/events/types'

const event = (id: string): StoryEvent => ({id, title: '合成' + id, importance: 2, eventCategory: '发现',
  narrativeFunctions: [], description: ''})
const relation = (id: string, sourceEventId: string, targetEventId: string): EventRelation =>
  ({id, sourceEventId, targetEventId, relationType: 'causes', description: '', isCanonical: true})

describe('event form validation', () => {
  const input: EditAction = {kind: 'putEvent', event: event('a')}
  it('counts Unicode code points, preserves fact whitespace, and keeps functions independent of category', () => {
    const text = ' ✨\n'
    const draft = {kind: 'putEvent' as const, event: {...input.event, title: '星'.repeat(149) + '🌟', description: text}}
    const action = addFunction(addFunction(draft, ' 伏笔 '), '伏笔')
    expect(validate(action)).toBe('')
    expect(action).toEqual({...draft, event: {...draft.event, narrativeFunctions: ['伏笔']}})
    expect(validate({...draft, event: {...draft.event, title: draft.event.title + '🌟'}})).toMatch('150')
  })
  it('bounds individual labels, the number of functions and narrative notes', () => {
    expect(validate({...input, event: {...input.event, narrativeFunctions: ['a'.repeat(65)]}})).toMatch('64')
    expect(validate({...input, event: {...input.event, narrativeFunctions: Array.from({length: 33}, (_,i) => String(i))}})).toMatch('32')
    expect(validate({...input, event: {...input.event, description: '甲'.repeat(20001)}})).toMatch('20000')
  })
  it('rejects self-edges and accepts both directions of a reciprocal pair', () => {
    expect(validate({kind: 'putRelation', relation: relation('r','a','a')})).toMatch('不同')
    for (const [from,to] of [['a','b'],['b','a']]) {
      expect(validate({kind: 'putRelation', relation: relation('r',from,to)})).toBe('')
    }
  })
})

describe('directed overview layout', () => {
  it('keeps reciprocal and parallel paths distinct across cyclic and disconnected components', () => {
    const events = new Map(['a','b','c','d','e','f'].map(id => [id,event(id)]))
    const relations = [relation('1','a','b'),relation('2','b','a'),relation('3','a','b'),relation('4','b','c'),
      relation('5','c','a'),relation('6','d','e')]
    const result = overviewLayout(events, relations)
    expect(result.positions.size).toBe(6)
    const centers = Array.from(result.positions.values()).map(({x,y}) => {
      expect(x).toBeGreaterThan(0)
      expect(x).toBeLessThan(result.width)
      expect(y).toBeGreaterThan(0)
      expect(y).toBeLessThan(result.height)
      return [x,y].join(',')
    })
    expect(new Set(centers).size).toBe(6)
    expect(new Set(result.edges.map(e => e.path)).size).toBe(6)
    expect(result.edges.map(e => e.relation.id).sort()).toEqual(relations.map(r => r.id))
  })
})
