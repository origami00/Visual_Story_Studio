import { expect, it } from 'vitest'
import { applyEditorChange, editorText } from './lineEndings'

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
