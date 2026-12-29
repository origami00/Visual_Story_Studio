import { afterEach, expect, it, vi } from 'vitest'
import { loadExportOptions, saveExportOptions, verbatimText } from './exportSettings'

const key = 'vss.writer.export.preferences.v1'
function storage(value?: string) {
  const data = new Map<string, string>()
  if (value !== undefined) data.set(key, value)
  vi.stubGlobal('localStorage', {
    getItem: (name: string) => data.get(name) ?? null,
    setItem: (name: string, contents: string) => data.set(name, contents),
  })
  return data
}
afterEach(() => { vi.unstubAllGlobals() })

it('defaults to one UTF-8 text file with original whitespace', () => {
  storage()
  expect(loadExportOptions()).toEqual({
    format: 'txt', split: false, includeWork: true, includeChapter: true,
    separation: 'blank', indent: false, lineEnding: 'original', bom: false, fileStem: '',
  })
})

it('round-trips formatting while excluding manuscript and destination fields', () => {
  const data = storage()
  const options = {
    ...loadExportOptions(), split: true, includeWork: false, includeChapter: false, bom: true,
    separation: 'rule' as const, indent: true, lineEnding: 'crlf' as const,
    fileStem: '私人作品', path: '私人目录', workId: '私人编号', sample: '私人正文',
  }
  saveExportOptions(options)
  expect([...data.keys()]).toEqual([key])
  expect(data.get(key)).not.toMatch(/私人|fileStem|workId|sample|path/)
  expect(loadExportOptions()).toEqual({
    format: 'txt', split: true, includeWork: false, includeChapter: false,
    separation: 'rule', indent: true, lineEnding: 'crlf', bom: true, fileStem: '',
  })
})

it('reads valid fields independently and rejects malformed or unsupported preferences', () => {
  storage('{"format":"docx","lineEnding":"crlf","bom":true,"indent":true,"split":1,"separation":"oops","fileStem":"x"}')
  expect(loadExportOptions()).toMatchObject({
    format: 'docx', lineEnding: 'original', bom: false, indent: true, split: false, separation: 'blank', fileStem: '',
  })
  storage('{"format":"markdown","lineEnding":"lf","bom":true}')
  expect(loadExportOptions()).toMatchObject({ format: 'markdown', lineEnding: 'lf', bom: false })
  storage('{')
  expect(loadExportOptions().format).toBe('txt')
})

it('allows a session to export when preference storage is unavailable', () => {
  const denied = () => { throw new Error('unavailable') }
  vi.stubGlobal('localStorage', { getItem: denied, setItem: denied })
  expect(loadExportOptions().lineEnding).toBe('original')
  expect(() => saveExportOptions(loadExportOptions())).not.toThrow()
})

it('creates a one-file verbatim TXT without changing the caller or retaining extra fields', () => {
  storage()
  const source = Object.freeze({
    ...loadExportOptions(), format: 'docx' as const, split: true, includeWork: true, includeChapter: true,
    separation: 'page' as const, indent: true, lineEnding: 'crlf' as const, bom: true,
    fileStem: '船票𠮷', sample: '私人正文',
  })
  expect(verbatimText(source)).toStrictEqual({
    format: 'txt', split: false, includeWork: false, includeChapter: false, separation: 'verbatim',
    indent: false, lineEnding: 'original', bom: false, fileStem: source.fileStem,
  })
})

it('skips all preference writes for verbatim exports, preserving even the legacy newline choice', () => {
  const data = storage()
  const regular = {
    ...loadExportOptions(), split: true, includeChapter: false, separation: 'none' as const,
    lineEnding: 'crlf' as const, indent: true, bom: true,
  }
  saveExportOptions(regular)
  const before = data.get(key)
  const setItem = vi.spyOn(localStorage, 'setItem')
  const once = verbatimText({ ...regular, fileStem: '本次文件' })
  saveExportOptions(once)
  saveExportOptions({ ...once, format: 'pdf', split: true, bom: true })
  expect(setItem).not.toHaveBeenCalled()
  expect(data.get(key)).toBe(before)
  expect(loadExportOptions()).toStrictEqual(regular)
  saveExportOptions({ ...regular, separation: 'rule' })
  expect(loadExportOptions().separation).toBe('rule')
})

it('never creates a verbatim preference and discards a whole injected verbatim record', () => {
  const data = storage()
  const defaults = loadExportOptions()
  const once = verbatimText({ ...defaults, fileStem: '私人文件' })
  saveExportOptions(once)
  expect(data.size).toBe(0)
  for (const record of [once, { ...once, format: 'markdown', split: true, indent: true, lineEnding: 'lf' }]) {
    data.set(key, JSON.stringify(record))
    expect(loadExportOptions()).toStrictEqual(defaults)
  }
})
