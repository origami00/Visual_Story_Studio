import type { SceneNode } from './types'

type Card = Pick<SceneNode, 'id' | 'parentId' | 'workId' | 'templateId'>
type Key = Pick<KeyboardEvent, 'key'> & Partial<Pick<KeyboardEvent,
  'altKey' | 'ctrlKey' | 'shiftKey' | 'metaKey' | 'repeat' | 'isComposing' | 'keyCode'>>
type Placement = { targetId: string, side: 'before' | 'after' }

function siblings(a: Card, b: Card) {
  return a.id !== b.id && a.parentId === b.parentId && a.workId === b.workId && a.templateId === b.templateId
}

export function cardShortcut(cards: readonly Card[], index: number, key: Key, canMove: boolean): Placement | null {
  const source = cards[index]
  if (!canMove || !source || !key.altKey || key.repeat || key.ctrlKey || key.shiftKey || key.metaKey ||
      key.isComposing || key.keyCode === 229) return null
  const step = key.key === 'ArrowUp' ? -1 : key.key === 'ArrowDown' ? 1 : 0
  if (!step) return null
  // A child scene can follow its parent immediately in the flattened board.
  for (let i = index + step; cards[i]; i += step) {
    if (siblings(source, cards[i])) return { targetId: cards[i].id, side: step < 0 ? 'before' : 'after' }
  }
  return null
}

export function cardDrop(source: Card, target: Card, point: { x: number, y: number },
  rect: Pick<DOMRect, 'left' | 'top' | 'width' | 'height'>, horizontal: boolean): Placement | null {
  const x = point.x - rect.left
  const y = point.y - rect.top
  if (!siblings(source, target) || !(x >= 0 && x < rect.width && y >= 0 && y < rect.height)) return null
  const before = horizontal ? x < rect.width / 2 : y < rect.height / 2
  return { targetId: target.id, side: before ? 'before' : 'after' }
}
