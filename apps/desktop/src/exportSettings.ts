import type { ExportOptions } from './exportApi'

const key = 'vss.writer.export.preferences.v1'
const defaults: ExportOptions = {
  format: 'txt', split: false, includeWork: true, includeChapter: true,
  separation: 'blank', indent: false, lineEnding: 'original', bom: false, fileStem: '',
}

function allowed<T extends string>(value: unknown, choices: readonly T[], fallback: T): T {
  return choices.find(choice => choice === value) ?? fallback
}

function preferences(value: unknown): Omit<ExportOptions, 'fileStem'> {
  const data = (value && typeof value === 'object' ? value : {}) as Record<string, unknown>
  const flag = (name: 'split' | 'includeWork' | 'includeChapter' | 'indent' | 'bom') =>
    typeof data[name] === 'boolean' ? data[name] : defaults[name]
  const format = allowed(data.format, ['txt', 'markdown', 'docx', 'html', 'epub', 'pdf'], defaults.format)
  return {
    format, split: flag('split'), includeWork: flag('includeWork'), includeChapter: flag('includeChapter'),
    separation: allowed(data.separation, ['none', 'blank', 'rule', 'page'], defaults.separation),
    indent: flag('indent'),
    lineEnding: format === 'txt' || format === 'markdown'
      ? allowed(data.lineEnding, ['original', 'lf', 'crlf'], defaults.lineEnding) : 'original',
    bom: format === 'txt' && flag('bom'),
  }
}

export function loadExportOptions(): ExportOptions {
  try {
    return { ...preferences(JSON.parse(localStorage.getItem(key) ?? 'null')), fileStem: '' }
  } catch { return { ...defaults } }
}

export function saveExportOptions(options: ExportOptions): void {
  try { localStorage.setItem(key, JSON.stringify(preferences(options))) }
  catch { /* The dialog still holds the current formatting choices. */ }
}
