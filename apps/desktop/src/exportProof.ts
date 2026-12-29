import { validFolder, validId } from './backupCatalog'
import type { ExportFolder, ExportOptions, ExportPreview, ExportRequest, ExportResult, ReviewPage } from './exportApi'
import { differencePosition, differenceRange } from './exportDifference'
import type { Chapter } from './native'

const digest = (value: unknown) => typeof value === 'string' && /^[0-9a-f]{64}$/u.test(value)
const count = (n: number) => Number.isSafeInteger(n) && n >= 0
const component = (name: unknown): name is string => typeof name === 'string' && name.length > 0 &&
  name.length <= 240 && !/[\u0000-\u001f\\/:*?"<>|]|[. ]$/u.test(name)
const extension = { txt: 'txt', markdown: 'md', docx: 'docx', html: 'html', epub: 'epub', pdf: 'pdf' }
const pathKey = (path: string) => path.replaceAll('/', '\\').replace(/^\\\\\?\\/, '')
const folderKey = (path: string) => pathKey(path).replace(/\\+$/, '')

export function checkedFolder(folder: ExportFolder) {
  if (!validId(folder?.token) || !validFolder(folder.path)) throw Error('无法核对导出位置，请重新选择文件夹。')
  return folder
}

function validComparison(preview: ExportPreview, page?: ReviewPage) {
  const { verbatim, existingDigest, difference, items } = preview
  if (!verbatim || !existingDigest || existingDigest === verbatim.sha256) return difference === undefined
  const target = differencePosition(preview)
  if (!difference || !target) return false
  if (!page) return true
  if (difference.chapterId === page.chapterId)
    return target.page <= page.pages && (difference.kind !== 'existingLonger' || target.page === page.pages) &&
      (target.page !== page.page || !!differenceRange(preview, page))

  // Non-whitespace counts alone cannot distinguish "A ", " B" from "A", "  B".
  // A page of another chapter accounts for at least its own UTF-8 byte length.
  const before = page.order <= target.index
  const available = before ? difference.pageStartByte - (target.page - 1) * 2048 : verbatim.bytes - difference.byteOffset - 1
  const neighbors = before ? items.slice(0, target.index) : items.slice(target.index + 1)
  const bytes = new TextEncoder().encode(page.text).length
  return neighbors.reduce((n, item) => n + (item.chapterId === page.chapterId ?
    Math.max(bytes, item.characters) : item.characters), 0) <= available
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
  if (options.separation === 'verbatim') {
    if (!verbatimDigest(preview, options)) throw Error('无法核对原样 TXT 的字节数或 SHA-256，请重新预览。')
  } else if (preview.verbatim !== undefined) throw invalid()
  if (!validComparison(preview)) throw Error('无法核对同名 TXT 的差异位置，请重新预览。')
  return preview
}

async function verifyDigest(bytes: Uint8Array<ArrayBuffer>, expected: string | null) {
  const message = '无法核对原样 TXT 预览的 SHA-256，请重新预览。'
  if (!globalThis.crypto?.subtle) throw Error(message)
  const hash = await crypto.subtle.digest('SHA-256', bytes)
    .catch(() => { throw Error(message) })
  const actual = Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2, '0')).join('')
  if (actual !== expected) throw Error(message)
}

// Never substitute a truncated sample for the full native digest. A shorter
// existing file may still be completely known, even if it ends mid-scalar.
export async function verifyCompleteSample(preview: ExportPreview) {
  const { verbatim, difference, truncated } = preview
  if (!verbatim || (truncated && difference?.kind !== 'existingShorter')) return
  const bytes = new TextEncoder().encode(preview.sample)
  if (!truncated) await verifyDigest(bytes, verbatim.sha256)
  if (difference?.kind === 'existingShorter' && difference.byteOffset <= bytes.length)
    await verifyDigest(bytes.subarray(0, difference.byteOffset), preview.existingDigest)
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
function validWindow({ text, page, pages }: ReviewPage, characters: number) {
  // Match export/review.rs: 2048 Unicode scalars, plus the LF only if
  // the boundary would split CRLF. Only the final window may be shorter.
  if (typeof text !== 'string' || text.length > 4096 || /[\uD800-\uDFFF]/u.test(text)) return false
  const size = [...text].length
  if (!size) return pages === 1 && characters === 0
  if (pages === 1 && size < characters) return false
  if (size > 2048) return size === 2049 && text.endsWith('\r\n')
  return page === pages || size === 2048
}

export function checkedPage(value: ReviewPage, preview: ExportPreview, position: ReviewPosition) {
  const item = preview.items[position.index]
  if (!value || !item || value.sourceHash !== preview.sourceHash || value.chapterId !== item.chapterId ||
      value.order !== position.index + 1 || !count(value.pages) || !count(value.page) ||
      !value.page || value.page > value.pages || value.page !== (position.page ?? value.pages) ||
      !validWindow(value, item.characters) || !validComparison(preview, value))
    throw Error('核对片段与预览不符，请重新预览。')
  return value
}

// The verbatim sample contains the first 4096 body scalars, including literal
// form feeds. Its UTF-8 size is exact unless the native preview was cut short.
function verbatimDigest(preview: ExportPreview, options: ExportOptions) {
  const { sample, characters, truncated, verbatim } = preview
  if (!verbatim || !count(verbatim.bytes) || !digest(verbatim.sha256) ||
      options.format !== 'txt' || options.split !== false || options.includeWork !== false ||
      options.includeChapter !== false || options.indent !== false || options.bom !== false ||
      options.lineEnding !== 'original' || typeof options.fileStem !== 'string' ||
      preview.group !== null || preview.files.length !== 1 || !preview.files[0].endsWith('.txt') ||
      typeof sample !== 'string' || sample.length > 8192 || /[\uD800-\uDFFF]/u.test(sample) ||
      typeof truncated !== 'boolean' || !count(characters)) return
  let size = 0, nonWhitespace = 0
  for (const scalar of sample) {
    size++
    // Match Rust char::is_whitespace, including U+0085 and excluding U+FEFF.
    if (!/\p{White_Space}/u.test(scalar)) nonWhitespace++
  }
  if (truncated ? size !== 4096 || nonWhitespace > characters : size > 4096 || nonWhitespace !== characters) return
  const bytes = new TextEncoder().encode(sample).length
  if (truncated ? verbatim.bytes < bytes + Math.max(1, characters - nonWhitespace) : verbatim.bytes !== bytes) return
  return verbatim
}

function validOutput({ bytes, verbatim }: ExportResult, preview: ExportPreview, { options }: ExportRequest) {
  if (!count(bytes) || !validComparison(preview)) return false
  if (options.separation === 'verbatim') {
    const expected = verbatimDigest(preview, options)
    return !!expected && bytes === expected.bytes && verbatim?.bytes === bytes && verbatim.sha256 === expected.sha256
  }
  if (preview.verbatim !== undefined || verbatim !== undefined) return false
  if (options.format !== 'txt' && options.format !== 'markdown') return bytes > 0
  const bom = options.format === 'txt' && options.bom ? 3 * preview.files.length : 0
  // Text exports retain every non-whitespace body scalar. Each needs at
  // least one byte, regardless of newline conversion or extra headings.
  if (bytes < preview.characters + bom) return false
  if (!bytes && (options.format !== 'txt' || preview.sample || options.includeWork ||
      (options.includeChapter && preview.items.some(row => row.title)) || (!options.split && preview.chapters > 1)))
    return false
  // The native sample suppresses BOM, substitutes visible page separators
  // for form feeds and, in split mode, contains only the first file.
  if (preview.truncated || preview.files.length !== 1 || preview.sample.includes('—— 分页 ——')) return true
  return bytes === new TextEncoder().encode(preview.sample).byteLength + bom
}

export function checkedReceipt(value: ExportResult, jobId: string, folder: ExportFolder, preview: ExportPreview,
  request: ExportRequest) {
  const parent = folderKey(folder.path) + '\\'
  const target = parent + (preview.group ?? preview.files[0])
  const destinationKey = preview.group ? folderKey : pathKey
  const recovery = value?.recoveryPath
  const backup = typeof recovery === 'string' ? pathKey(recovery) : ''
  if (!value || value.jobId !== jobId || value.sourceHash !== preview.sourceHash || value.count !== preview.files.length ||
      !validOutput(value, preview, request) || typeof value.path !== 'string' || destinationKey(value.path) !== target ||
      (preview.existingDigest ? !backup.startsWith(parent) ||
        !/^\.vss-export-recovery-[0-9a-f]{32}\.bak$/u.test(backup.slice(parent.length)) : recovery !== null))
    throw Error('无法核对导出回执，文件可能已写入。请先检查目标目录，再重新预览。')
  return value
}
