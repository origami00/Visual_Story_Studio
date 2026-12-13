import type { EventRelation, StoryEvent } from './types'

export interface RelationStep {
  from: string
  to: string
  records: EventRelation[]
}

// Keep all qualifying parallel records for each directed hop. The native graph
// is ordered by creation time and ID, which also breaks ties between routes.
export function relationPath(events: ReadonlyMap<string, StoryEvent>, relations: readonly EventRelation[],
  start: string, end: string, type: string, includeConjecture: boolean): RelationStep[] | null {
  if (!events.has(start) || !events.has(end)) return null
  const outgoing = new Map<string, Map<string, RelationStep>>()
  for (const r of relations) {
    if ((!includeConjecture && !r.isCanonical) || (type && r.relationType !== type) ||
      !events.has(r.sourceEventId) || !events.has(r.targetEventId)) continue
    let peers = outgoing.get(r.sourceEventId)
    if (!peers) { peers = new Map(); outgoing.set(r.sourceEventId, peers) }
    const step = peers.get(r.targetEventId)
    if (step) step.records.push(r)
    else peers.set(r.targetEventId, {from: r.sourceEventId, to: r.targetEventId, records: [r]})
  }

  const previous = new Map<string, RelationStep>()
  const queue = [start]
  for (let i = 0; i < queue.length; i++) {
    const hops = outgoing.get(queue[i])
    if (!hops) continue
    for (const hop of hops.values()) {
      // A query from an event back to itself requires an actual return edge.
      if (hop.to === end) {
        const steps = [hop]
        let cursor = hop.from
        while (cursor !== start) {
          const preceding = previous.get(cursor)!
          steps.push(preceding)
          cursor = preceding.from
        }
        return steps.reverse()
      }
      if (hop.to !== start && !previous.has(hop.to)) {
        previous.set(hop.to, hop)
        queue.push(hop.to)
      }
    }
  }
  return null
}
