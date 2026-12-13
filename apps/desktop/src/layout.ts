// Writing-only geometry adapted from the local P0-06 prototype at c08454e.
// Store area identities and proportions only. The editor owns the draft.
export type Kind = 'tree' | 'script' | 'properties' | 'preview' | 'history'
export type Axis = 'x' | 'y'
export type View = { id: string; kind: Kind }
export type Split = { id: string; axis: Axis; ratio: number; first: Node; second: Node }
export type Node = View | Split
export type Rect = { x: number; y: number; width: number; height: number }
export type Region = { view: View; rect: Rect }
export type Gutter = { node: Split; frame: Rect; rect: Rect; low: number; high: number }
export const GAP = 5
export const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(v, b))
export const uid = () => crypto.randomUUID()

export function leaves(node: Node): View[] {
  return 'kind' in node ? [node] : [...leaves(node.first), ...leaves(node.second)]
}

export function replace(node: Node, id: string, child: Node): Node {
  if (node.id === id) return child
  if ('kind' in node) return node
  const first = replace(node.first, id, child)
  const second = replace(node.second, id, child)
  return first === node.first && second === node.second ? node : { ...node, first, second }
}

export function removeView(node: Node, id: string): Node {
  return id === 'script' ? node : detach(node,id)
}

function detach(node: Node, id: string): Node {
  if ('kind' in node) return node
  if (node.first.id === id) return node.second
  if (node.second.id === id) return node.first
  const first=detach(node.first,id), second=detach(node.second,id)
  return first===node.first && second===node.second ? node : {...node,first,second}
}

export function splitView(root: Node, view: View, axis: Axis, ratio: number, before: boolean, copy: View, id: string = uid()): Node {
  return replace(root, view.id, {
    id, axis, ratio: clamp(ratio, .02, .98),
    first: before ? copy : view, second: before ? view : copy,
  })
}

/** Move the same editor instance beside an existing pane. No editor state is copied. */
export function dockView(root:Node, source:string, target:string, axis:Axis, before:boolean, splitId:string=uid()):Node {
  if (source===target) return root
  const panes=leaves(root)
  const item=panes.find(view=>view.id===source)
  const destination=panes.find(view=>view.id===target)
  if (!item || !destination) return root
  return splitView(detach(root,source),destination,axis,.5,before,item,splitId)
}

/** The minimum is computed from the actual tree, never from a fixed grid. */
const minimum: Record<Kind, [number, number]> = {
  tree: [185, 144], script: [244, 172], preview: [188, 130], properties: [205, 144], history: [308, 310],
}
export function measure(node: Node): [number, number] {
  if ('kind' in node) return minimum[node.kind]
  const [a, b] = measure(node.first)
  const [c, d] = measure(node.second)
  return node.axis === 'x' ? [a + c + GAP, Math.max(b, d)] : [Math.max(a, c), b + d + GAP]
}

export function fits(node: Node, frame: Pick<Rect, 'width' | 'height'>) {
  const [w, h] = measure(node)
  return w <= frame.width && h <= frame.height
}

/** A small screen projects a subset of the layout, never mutating the saved tree. */
export function projected(root: Node, width: number, height: number, primary: string, solo?: string): Node {
  const views = leaves(root)
  const main = views.find(v => v.id === primary) ?? views[0]
  if (solo) return views.find(v => v.id === solo) ?? main
  if (height < 360 || width <= 700) return main
  let visible = root
  const priority: Kind[] = ['properties', 'preview', 'tree', 'history', 'script']
  const others = views.filter(v => v.id !== main.id).sort((a, b) => priority.indexOf(a.kind) - priority.indexOf(b.kind))
  for (const v of others) {
    const tuck = width <= 960 && ['preview', 'properties'].includes(v.kind) && views.length >= 3
    if (tuck || !fits(visible, { width, height })) visible = removeView(visible, v.id)
  }
  return visible
}

export function arrange(root: Node, width: number, height: number) {
  const areas: Region[] = []
  const gutters: Gutter[] = []
  function place(node: Node, frame: Rect) {
    if ('kind' in node) { areas.push({ view: node, rect: frame }); return }
    const horizontal = node.axis === 'x'
    const size = horizontal ? 'width' : 'height'
    const { axis } = node
    const space = frame[size] - GAP
    const low = measure(node.first)[horizontal ? 0 : 1]
    const high = space - measure(node.second)[horizontal ? 0 : 1]
    const length = clamp(Math.round(space * node.ratio), low, high)
    const start = frame[axis] + length
    const rect = { ...frame, [axis]: start, [size]: GAP }
    gutters.push({ node, rect, frame, low, high })
    place(node.first, { ...frame, [size]: length })
    place(node.second, { ...frame, [axis]: start + GAP, [size]: space - length })
  }
  place(root, { x: 0, y: 0, width, height })
  return { areas, gutters }
}

export function resize(root: Node, gutter: Gutter, length: number) {
  const { node, frame, low, high } = gutter
  const size = node.axis === 'x' ? frame.width : frame.height
  const ratio = clamp(length, low, high) / (size - GAP)
  // A narrow viewport may temporarily hide children, keep the authoritative subtree.
  function update(n: Node): Node {
    if ('kind' in n) return n
    if (n.id === node.id) return { ...n, ratio }
    return { ...n, first: update(n.first), second: update(n.second) }
  }
  return update(root)
}

export function adjacent(a: Rect, b: Rect) {
  const dx = Math.max(a.x, b.x) - Math.min(a.x + a.width, b.x + b.width)
  const dy = Math.max(a.y, b.y) - Math.min(a.y + a.height, b.y + b.height)
  return (dx === GAP && dy < 0) || (dy === GAP && dx < 0)
}

export const maxViews = 24
export function validLayout(value: unknown): value is Node {
  const ids = new Set<string>()
  let hasScript = false
  function validNode(n: Node, depth: number): boolean {
    if (!n || typeof n !== 'object' || Array.isArray(n) || depth > maxViews ||
        ids.size >= 2 * maxViews - 1 || typeof n.id !== 'string' ||
        !/^[a-zA-Z0-9-]{1,80}$/.test(n.id) || ids.has(n.id)) return false
    ids.add(n.id)
    if ('kind' in n) {
      if (n.kind === 'script') hasScript = true
      return Object.keys(n).length === 2 && ['tree','properties','script','preview','history'].includes(n.kind)
        && (n.kind === 'script') === (n.id === 'script')
    }
    return Object.keys(n).length === 5 && (n.axis === 'x' || n.axis === 'y') &&
      Number.isFinite(n.ratio) && n.ratio > 0 && n.ratio < 1 &&
      validNode(n.first, depth + 1) && validNode(n.second, depth + 1)
  }
  return validNode(value as Node, 0) && hasScript
}

/**
 * Two neighbours can be on opposite sides of a nested split. Dropping a leaf
 * alone would let its sibling take the space even if a different pane was kept.
 * When their union is rectangular, reconstruct the cuts from the visible boxes.
 * At T junctions keep the other views and reflow the discarded pane's branch.
 */
export function joinViews(root: Node, regions: Region[], source: View, target: View): Node {
  if (target.kind === 'script') return root
  const a = regions.find(r => r.view.id === source.id)?.rect
  const b = regions.find(r => r.view.id === target.id)?.rect
  if (!a || !b || !adjacent(a, b)) return root
  const fallback = removeView(root, target.id)
  if (regions.length !== leaves(root).length) return fallback
  const parallel = a.y === b.y && a.height === b.height || a.x === b.x && a.width === b.width
  if (!parallel) return fallback
  const combined: Rect = {
    x: Math.min(a.x, b.x), y: Math.min(a.y, b.y),
    width: a.x === b.x ? a.width : a.width + GAP + b.width,
    height: a.y === b.y ? a.height : a.height + GAP + b.height,
  }
  const next = regions.filter(r => r.view.id !== target.id)
    .map(r => r.view.id === source.id ? { view: source, rect: combined } : r)
  function pack(panes: Region[], preferred: Axis): Node | undefined {
    if (panes.length === 1) return panes[0].view
    const axes: Axis[] = [preferred, preferred === 'x' ? 'y' : 'x']
    for (const axis of axes) {
      const dimension = axis === 'x' ? 'width' : 'height'
      const start = Math.min(...panes.map(p => p.rect[axis]))
      const end = Math.max(...panes.map(p => p.rect[axis] + p.rect[dimension]))
      const cuts = new Set(panes.map(p => p.rect[axis] + p.rect[dimension]))
      for (const cut of cuts) {
        if (cut >= end) continue
        const left = panes.filter(p => p.rect[axis] + p.rect[dimension] <= cut)
        const right = panes.filter(p => p.rect[axis] >= cut + GAP)
        if (!right.length || left.length + right.length !== panes.length) continue
        const first = pack(left, axis)
        const second = pack(right, axis)
        if (first && second) return { id: uid(), axis, ratio: (cut - start) / (end - start - GAP), first, second }
        // A full-width cut through a slicing layout must also have two slicing subtrees.
        return undefined
      }
    }
  }
  return pack(next, 'axis' in root ? root.axis : 'x') ?? fallback
}
