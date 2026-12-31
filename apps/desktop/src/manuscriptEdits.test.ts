import { expect, it } from 'vitest'
import { editorText } from './lineEndings'
import { ManuscriptEdits } from './manuscriptEdits'

const range = { start: 1, end: 2 }

it('remembers the clipboard line breaks on paste, undo and redo, even in an LF-only view', () => {
  for (const before of ['雾\r\n深雪', '雾\n深雪', '雾']) {
    const edits = new ManuscriptEdits()
    const raw = '首行\r\n次行\r末行\n'
    const after = edits.apply(before, editorText(raw), { start: 0, end: editorText(before).length }, 'insertFromPaste', raw)
    expect(after).toBe(raw)
    expect(edits.apply(after, editorText(before), undefined, 'historyUndo')).toBe(before)
    expect(edits.apply(before, editorText(raw), undefined, 'historyRedo')).toBe(raw)
  }
})

it('tracks raw-only clipboard replacements without recycling a stale paste into another event', () => {
  const edits = new ManuscriptEdits()
  const before = '甲\r\n乙', after = '甲\r乙', visible = '甲\n乙'
  expect(edits.apply(before, visible, range, 'insertFromPaste', after)).toBe(after)
  expect(edits.apply(after, visible, undefined, 'historyUndo')).toBe(before)
  expect(edits.apply(before, visible, undefined, 'historyRedo')).toBe(after)
  expect(edits.apply(after, visible, undefined, 'insertText', before)).toBe(after)
  expect(edits.apply(after, visible, undefined, 'insertFromPaste', '甲\n错')).toBe(after)
})

it('restores a deleted CRLF even when no CR remains in the chapter', () => {
  const edits = new ManuscriptEdits()
  const before = '甲\r\n\n乙'
  const after = edits.apply(before, '甲\n乙', range)
  expect(after).toBe('甲\n乙')
  expect(edits.apply(after, editorText(before), undefined, 'historyUndo')).toBe(before)
  expect(edits.apply(before, after, undefined, 'historyRedo')).toBe(after)
})

it('keeps distinct spellings through text edits, saves, and multiple undo steps', () => {
  const edits = new ManuscriptEdits()
  const before = '甲\n\r\n\r乙'
  const first = edits.apply(before, '甲\n\n乙', range)
  expect(first).toBe('甲\r\n\r乙')
  const added = edits.apply(first, '字甲\n\n乙')
  expect(edits.apply(added, editorText(added))).toBe(added)
  const last = edits.apply(added, '字甲\n乙', { start: 2, end: 3 })
  expect(last).toBe('字甲\r乙')
  expect(edits.apply(last, editorText(added), undefined, 'historyUndo')).toBe(added)
  expect(edits.apply(added, editorText(first), undefined, 'historyUndo')).toBe(first)
  expect(edits.apply(first, editorText(before), undefined, 'historyUndo')).toBe(before)
})

it('discards redo after a new edit and never substitutes text for a different undo', () => {
  const edits = new ManuscriptEdits()
  const before = '甲\n\r\n乙'
  const after = edits.apply(before, '甲\n乙', range)
  expect(after).toBe('甲\r\n乙')
  expect(edits.apply(after, editorText(before), undefined, 'historyUndo')).toBe(before)
  const branch = edits.apply(before, '甲\n\n丙')
  expect(edits.apply(branch, '甲\n丙', undefined, 'historyRedo')).toBe('甲\n丙')
  edits.apply('甲\r\n\n乙', '甲\n乙', range)
  expect(edits.apply('甲\n乙', '甲\n\n丙', undefined, 'historyUndo')).toBe('甲\n\n丙')
})

it('skips large changes and isolates new chapter views', () => {
  const edits = new ManuscriptEdits()
  const before = '甲\r\n' + '字'.repeat(32_768) + '\n乙'
  const after = edits.apply(before, '甲\n乙', { start: 1, end: 32_770 })
  expect(after).toBe('甲\n乙')
  expect(edits.apply(after, editorText(before), undefined, 'historyUndo')).toBe(editorText(before))
  edits.apply('甲\r\n\n乙', after, range)
  expect(new ManuscriptEdits().apply(after, '甲\n\n乙', undefined, 'historyUndo')).toBe('甲\n\n乙')
})
