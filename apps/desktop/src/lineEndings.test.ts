import { expect, it } from 'vitest'
import { applyEditorChange, editorText, inputRange } from './lineEndings'

it('preserves CRLF, Unicode and blank lines across an untouched read and a continuation', () => {
  const raw = '甲\r\n\r\ne\u0301𠮷👩‍💻尾'
  const dom = editorText(raw)
  expect(dom.indexOf('𠮷')).toBe(5)
  expect(applyEditorChange(raw, dom)).toBe(raw)
  expect(applyEditorChange(raw, dom + '\n续')).toBe(raw + '\r\n续')
})

it('preserves both untouched sides of a change in a document with mixed line breaks', () => {
  const raw = '序\n首行\r\n第二行\r尾声\n'
  expect(applyEditorChange(raw, '序\n首行\n调整\n尾声\n')).toBe('序\n首行\r\n调整\r尾声\n')
  expect(applyEditorChange(raw, '')).toBe('')
  expect(editorText(applyEditorChange('甲\r乙\n丙', '甲\n\n丙'))).toBe('甲\n\n丙')
  expect(applyEditorChange('序\r\n甲\r乙\n丙\r\n尾', '序\n甲\n\n丙\n尾')).toBe('序\r\n甲\r\n\n丙\r\n尾')
})

it('deletes the selected break when adjacent CRLF, LF, and CR look identical', () => {
  const raw = '𠮷\r\n\n\r尾'
  const view = '𠮷\n\n尾'
  expect(applyEditorChange(raw, view, { start: 2, end: 3 })).toBe('𠮷\n\r尾')
  expect(applyEditorChange(raw, view, { start: 3, end: 4 })).toBe('𠮷\r\n\r尾')
  expect(applyEditorChange(raw, view, { start: 4, end: 5 })).toBe('𠮷\r\n\n尾')
  expect(applyEditorChange('甲\r\n\n乙', '甲\n乙', { start: 1, end: 2 })).toBe('甲\n乙')
})

it('uses only a selection that explains the new value and keeps adjacent lines distinct', () => {
  const raw = '甲\r\n\n乙'
  expect(applyEditorChange(raw, '甲\n注\n乙', { start: 1, end: 2 })).toBe('甲\r\n注\n乙')
  expect(applyEditorChange(raw, '甲\n\n丙', { start: 1, end: 2 })).toBe('甲\r\n\n丙')
  expect(applyEditorChange(raw, '甲\n乙', { start: -1, end: 8 })).toBe('甲\r\n乙')
  expect(applyEditorChange('甲\r字\n乙', '甲\n\n乙', { start: 2, end: 3 })).toBe('甲\r\n\n乙')
})

it.each([
  ['deleteContentBackward', 3, 2, '𠮷\n\r尾'],
  ['deleteContentForward', 2, 2, '𠮷\n\r尾'],
  ['deleteContentForward', 3, 3, '𠮷\r\n\r尾'],
  ['deleteContentBackward', 5, 4, '𠮷\r\n\n尾'],
  ['insertLineBreak', 3, 4, '𠮷\r\n\r\n\n\r尾'],
  ['insertParagraph', 4, 5, '𠮷\r\n\n\r\n\r尾'],
] as const)('distinguishes the newline at the caret for %s at %i', (kind, before, after, expected) => {
  const raw = '𠮷\r\n\n\r尾'
  const value = editorText(expected)
  const range = inputRange(editorText(raw), value, kind,
    { start: before, end: before }, { start: after, end: after })
  expect(applyEditorChange(raw, value, range)).toBe(expected)
})

it('ignores an unrelated selection, undo, or unverified caret when recovering line breaks', () => {
  const before = '甲\n\n乙', after = '甲\n乙'
  const caret = { start: 2, end: 2 }
  expect(inputRange(before, after, 'historyUndo', caret, caret)).toBeUndefined()
  expect(inputRange(before, after, 'deleteContentBackward', caret, caret)).toBeUndefined()
  expect(inputRange(before, after, 'deleteContentForward', caret, { start: 2, end: 3 })).toBeUndefined()
  expect(inputRange(before, after, 'deleteContentForward', undefined, caret)).toBeUndefined()
  expect(inputRange(before, '甲\n\n', 'deleteContentForward', { start: 3, end: 3 },
    { start: 3, end: 3 })).toBeUndefined()
})
