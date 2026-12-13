import type { EventRelation, StoryEvent } from './types'

interface Point {x: number; y: number}
export const nodeWidth = 132
export const nodeHeight = 46

// Arrange connected components separately. The layout treats an edge as an adjacency
// only while finding components. Every rendered edge keeps its original direction.
export function overviewLayout(events: Map<string, StoryEvent>, relations: EventRelation[]) {
  const adjacent = new Map(Array.from(events.keys(), id => [id, new Set<string>()]))
  const pairs = new Map<string, EventRelation[]>()
  for (const r of relations) {
    if (!adjacent.has(r.sourceEventId) || !adjacent.has(r.targetEventId)) continue
    adjacent.get(r.sourceEventId)!.add(r.targetEventId)
    adjacent.get(r.targetEventId)!.add(r.sourceEventId)
    const key = JSON.stringify([r.sourceEventId,r.targetEventId].sort())
    const group = pairs.get(key) ?? []
    group.push(r)
    pairs.set(key, group)
  }
  const seen = new Set<string>()
  const tiles: {width: number; height: number; members: [string, Point][]}[] = []
  let area = 0
  for (const seed of events.keys()) {
    if (seen.has(seed)) continue
    const queue = [seed]
    seen.add(seed)
    for (let i = 0; i < queue.length; i++) {
      for (const id of adjacent.get(queue[i])!) {
        if (!seen.has(id)) { seen.add(id); queue.push(id) }
      }
    }
    const n = queue.length
    const rx = n === 1 ? 0 : Math.max(97, n * 28)
    const ry = n < 3 ? 0 : Math.max(65, n * 15)
    const width = 2 * rx + nodeWidth + 48, height = 2 * ry + nodeHeight + 48
    const members: [string, Point][] = queue.map((id, index) => {
      const angle = Math.PI + 2 * Math.PI * index / n
      return [id, {x: width / 2 + rx * Math.cos(angle), y: height / 2 + ry * Math.sin(angle)}]
    })
    tiles.push({width, height, members})
    area += width * height
  }
  const positions = new Map<string, Point>()
  const rowWidth = Math.sqrt(area * 1.8)
  let x = 0, y = 0, tall = 0, width = 1
  for (const tile of tiles) {
    if (x > 0 && x + tile.width > rowWidth) { x = 0; y += tall; tall = 0 }
    for (const [id, p] of tile.members) positions.set(id, {x: x + p.x, y: y + p.y})
    x += tile.width
    tall = Math.max(tall, tile.height)
    width = Math.max(width, x)
  }
  const edges: {relation: EventRelation; path: string}[] = []
  function boundary(node: Point, towards: Point): Point {
    const dx = towards.x - node.x, dy = towards.y - node.y
    const scale = Math.max(1, Math.abs(dx) / (nodeWidth / 2 + 2), Math.abs(dy) / (nodeHeight / 2 + 2))
    return {x: node.x + dx / scale, y: node.y + dy / scale}
  }
  for (const group of pairs.values()) {
    group.forEach((relation, index) => {
      const a = positions.get(relation.sourceEventId)!, b = positions.get(relation.targetEventId)!
      const dx = b.x - a.x, dy = b.y - a.y, length = Math.hypot(dx, dy) || 1
      // Keep reciprocal and parallel edges selectable as distinct curves.
      const lane = (index - (group.length - 1) / 2) * 28 * (relation.sourceEventId < relation.targetEventId ? 1 : -1)
      const bend = {x: (a.x + b.x) / 2 - dy / length * lane, y: (a.y + b.y) / 2 + dx / length * lane}
      const start = boundary(a, bend), end = boundary(b, bend)
      edges.push({relation, path: `M${start.x},${start.y} Q${bend.x},${bend.y} ${end.x},${end.y}`})
    })
  }
  return {positions, edges, width, height: Math.max(1, y + tall)}
}
