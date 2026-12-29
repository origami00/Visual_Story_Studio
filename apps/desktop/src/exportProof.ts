import { validFolder, validId } from './backupCatalog'
import type { ExportFolder, ExportPreview, ExportRequest, ExportResult, ReviewPage } from './exportApi'
import type { Chapter } from './native'

const digest = (value: unknown) => typeof value === 'string' && /^[0-9a-f]{64}$/u.test(value)
const count = (n: number) => Number.isSafeInteger(n) && n >= 0
const component = (name: unknown): name is string => typeof name === 'string' && name.length > 0 &&
  name.length <= 240 && !/[\u0000-\u001f\\/:*?"<>|]|[. ]$/u.test(name)
const extension = { txt: 'txt', markdown: 'md', docx: 'docx', html: 'html', epub: 'epub', pdf: 'pdf' }
const pathKey = (path: string) => path.replaceAll('/', '\\').replace(/^\\\\\?\\/, '').replace(/\\+$/, '')

export function checkedFolder(folder: ExportFolder) {
  if (!validId(folder?.token) || !validFolder(folder.path)) throw Error('无法核对导出位置，请重新选择文件夹。')
  return folder
}

export function checkedPreview(preview: ExportPreview, request: ExportRequest, hasFolder: boolean) {
  const { chapterIds, options } = request
  const { split, format } = options
  const invalid = () => Error('无法核对导出目录或章节顺序，请重新预览。')
  if (!preview || !digest(preview.sourceHash) || typeof preview.sample !== 'string' ||
      typeof preview.truncated !== 'boolean' || typeof preview.conflict !== 'boolean' ||
      !chapterIds.length || preview.chapters !== chapterIds.length ||
      !Array.isArray(preview.items) || preview.items.length !== chapterIds.length ||
      !Array.isArray(preview.files) || preview.files.length !== (split ? chapterIds.length : 1) ||
      (split ? !component(preview.group) : preview.group !== null) ||
      (preview.conflict && !hasFolder) ||
      (preview.existingDigest !== null && (!preview.conflict || split || !digest(preview.existingDigest)))) throw invalid()

  const width = Math.max(3, String(chapterIds.length).length)
  for (const [i, file] of preview.files.entries()) {
    if (!component(file) || !file.endsWith('.' + extension[format]) ||
        (split && !file.startsWith(String(i + 1).padStart(width, '0') + '-'))) throw invalid()
  }
  let sum = 0
  for (const [i, item] of preview.items.entries()) {
    if (!item || chapterIds[i] !== item.chapterId || typeof item.title !== 'string' || !count(item.characters)) throw invalid()
    sum += item.characters
  }
  if (!count(sum) || sum !== preview.characters) throw invalid()
  return preview
}

// Assembly labels may include a variant name, while the published heading may
// even be omitted. Use saved native headings for the delivery directory.
export function reviewCatalog(preview: ExportPreview, chapters: Chapter[]) {
  const original = new Map(chapters.filter(c => !c.archived).map((ch, i) => [ch.id, i + 1]))
  const titles = new Map<string, number>()
  for (const { title } of preview.items) {
    if (title) titles.set(title, (titles.get(title) ?? 0) + 1)
  }
  const rows = preview.items.map((item, i) => ({
    ...item, index: i, original: original.get(item.chapterId),
    duplicate: (titles.get(item.title) ?? 0) > 1,
    file: preview.files[preview.group ? i : 0],
  }))
  return { rows, empty: rows.filter(row => !row.characters), duplicates: rows.filter(row => row.duplicate) }
}

export interface ReviewPosition { index: number; page: number | null }
export function checkedPage(value: ReviewPage, preview: ExportPreview, position: ReviewPosition) {
  const item = preview.items[position.index]
  if (!value || !item || value.sourceHash !== preview.sourceHash || value.chapterId !== item.chapterId ||
      value.order !== position.index + 1 || !count(value.pages) || !count(value.page) ||
      !value.page || value.page > value.pages || value.page !== (position.page ?? value.pages) ||
      typeof value.text !== 'string' || value.text.length > 4098 || [...value.text].length > 2049 ||
      (!value.text && item.characters)) throw Error('核对片段与预览不符，请重新预览。')
  return value
}

export function checkedReceipt(value: ExportResult, jobId: string, folder: ExportFolder, preview: ExportPreview,
  request: ExportRequest) {
  const parent = pathKey(folder.path) + '\\'
  const target = parent + (preview.group ?? preview.files[0])
  const { options } = request
  const canBeEmpty = options.format === 'txt' && !preview.characters && !preview.sample && !options.includeWork && !options.bom &&
    (!options.includeChapter || preview.items.every(row => !row.title)) && (options.split || preview.chapters === 1)
  const recovery = value?.recoveryPath
  const backup = typeof recovery === 'string' ? pathKey(recovery) : ''
  if (!value || value.jobId !== jobId || value.sourceHash !== preview.sourceHash || value.count !== preview.files.length ||
      !count(value.bytes) || (!value.bytes && !canBeEmpty) || typeof value.path !== 'string' || pathKey(value.path) !== target ||
      (preview.existingDigest ? !backup.startsWith(parent) ||
        !/^\.vss-export-recovery-[0-9a-f]{32}\.bak$/u.test(backup.slice(parent.length)) : recovery !== null))
    throw Error('无法核对导出回执，文件可能已写入。请先检查目标目录，再重新预览。')
  return value
}
