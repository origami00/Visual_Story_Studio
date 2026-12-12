import { expect, it } from 'vitest'
import { descriptionError } from './worksApi'

it('validates work descriptions by Unicode scalars with multiline whitespace', () => {
  expect(descriptionError('')).toBe('')
  expect(descriptionError('　\t分行\r\n')).toBe('')
  expect(descriptionError('🎬'.repeat(2000))).toBe('')
  expect(descriptionError('🎬'.repeat(2000) + '。')).not.toBe('')
  for (const invalid of ['\v', '\0', '\u0085', '\ud800']) expect(descriptionError(invalid)).not.toBe('')
})
