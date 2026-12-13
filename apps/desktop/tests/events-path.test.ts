import { describe, expect, it } from 'vitest'
import { relationPath } from '../src/events/relationPath'
import type { EventRelation, StoryEvent } from '../src/events/types'

const event = (id: string): StoryEvent => ({id, title: '同名', eventCategory: '发现', narrativeFunctions: [],
  description: '', importance: 3})
const edge = (id: string, from: string, to: string, type = 'causes', canonical = true): EventRelation =>
  ({id, sourceEventId: from, targetEventId: to, relationType: type, isCanonical: canonical, description: id})
const events = new Map(['a','b','c','d','e','f'].map(id => [id,event(id)]))
const edges = [edge('1','a','b'),edge('2','a','b','reveals'),edge('3','b','c'),edge('4','c','a'),
  edge('5','a','c','线索',false),edge('6','c','foreign'),edge('7','foreign','f'),edge('8','d','e')]
const path = (a: string, b: string, type = '', conjecture = false) =>
  relationPath(events, edges, a, b, type, conjecture)?.map(step => step.records.map(r => r.id))
describe('registered directed event paths', () => {
  it('retains every qualifying parallel source on one shortest route', () => {
    expect(path('a','c')).toEqual([['1','2'],['3']])
    expect(path('a','c','causes')).toEqual([['1'],['3']])
    expect(path('a','c','',true)).toEqual([['5']])
    expect(path('a','c','线索')).toBeUndefined()
    expect(path('a','c','线索',true)).toEqual([['5']])
    expect(path('b','a')).toEqual([['3'],['4']])
  })
  it('requires a real nonempty cycle when querying the same event', () => {
    expect(path('a','a')).toEqual([['1','2'],['3'],['4']])
    expect(path('a','a','',true)).toEqual([['5'],['4']])
    expect(path('e','e')).toBeUndefined()
    expect(path('b','b','reveals')).toBeUndefined()
  })
  it('never crosses archived or foreign endpoints and never inverts a link', () => {
    expect(path('a','f')).toBeUndefined()
    expect(path('foreign','a')).toBeUndefined()
    expect(path('e','d')).toBeUndefined()
    expect(path('d','e')).toEqual([['8']])
  })
  it('handles deep chains iteratively and keeps deterministic ties without enumerating alternatives', () => {
    const count = 6000
    const ids = Array.from({length: count}, (_,i) => String(i))
    const graph = new Map(ids.map(id => [id,event(id)]))
    const links = ids.slice(1).map((id,i) => edge('edge'+id,ids[i],id))
    expect(relationPath(graph,links,'0',ids[count-1],'',false)).toHaveLength(count-1)
    const tied = [edge('ac','a','c'),edge('ab','a','b'),edge('bd','b','d'),edge('cd','c','d')]
    expect(relationPath(events,tied,'a','d','',false)?.map(s => s.records[0].id)).toEqual(['ac','cd'])
  })
})
