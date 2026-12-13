export interface TreeItem {
  id: string
  parentId: string | null
  levelId: string
  title: string
  summary: string
  notes: string
  order: number
  archived: boolean
}

export function arrange<T extends TreeItem>(nodes: T[]) {
  const byParent = new Map<string | null, T[]>()
  for (const node of nodes) {
    const siblings = byParent.get(node.parentId) ?? []
    if (!siblings.length) byParent.set(node.parentId, siblings)
    siblings.push(node)
  }
  for (const siblings of byParent.values()) siblings.sort((a,b) => a.order - b.order)
  const rows: { node: T; depth: number }[] = []
  const stack = (byParent.get(null) ?? []).map(node => ({node, depth: 0})).reverse()
  const visited = new Set<string>()
  while (stack.length) {
    const row = stack.pop()!
    if (visited.has(row.node.id)) continue
    visited.add(row.node.id)
    rows.push(row)
    const children = byParent.get(row.node.id) ?? []
    for (let i = children.length - 1; i >= 0; i--) {
      stack.push({node: children[i], depth: row.depth + 1})
    }
  }
  return { rows, byParent }
}

export function matchRows<T extends TreeItem>(rows: {node:T; depth:number}[], text: string, level: string,
  archived: boolean, linked: Set<string> | null, folded: Set<string>) {
  const query = text.trim().toLocaleLowerCase()
  const searching = Boolean(query || level || linked || archived)
  let hiddenDepth = Infinity
  return rows.filter(({node, depth}) => {
    if (!searching && depth > hiddenDepth) return false
    hiddenDepth = !searching && folded.has(node.id) ? depth : Infinity
    return node.archived === archived && (!level || node.levelId === level) &&
      (!linked || linked.has(node.id)) && (!query ||
      [node.title, node.summary, node.notes].some(value => value.toLocaleLowerCase().includes(query)))
  })
}

export function attributeMap(entries: {key:string; value:string}[]): Record<string,string> {
  const pairs: [string,string][] = []
  const seen = new Set<string>()
  for (const entry of entries) {
    const key = entry.key.trim()
    if (!key && !entry.value.trim()) continue
    if (!key) throw new Error('请为属性填写名称。')
    if (seen.has(key)) throw new Error('属性名称重复。')
    seen.add(key)
    pairs.push([key, entry.value])
  }
  return Object.fromEntries(pairs)
}
