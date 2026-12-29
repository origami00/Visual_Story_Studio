import type { ExportDifference, ExportPreview, ReviewPage } from './exportApi'

const pageSize = 2048
const encoder = new TextEncoder()
// A leading U+FEFF may be part of the author's text, including at page boundaries.
const decoder = new TextDecoder('utf-8', { ignoreBOM: true })
const nonWhitespace = (text: string) => [...text.replace(/\p{White_Space}/gu, '')].length
const positive = (n: number) => Number.isSafeInteger(n) && n > 0

// Only ever scan the bounded preview or one chapter page. Native offsets are
// UTF-8 bytes. Review pages count scalars, but CRLF is indivisible for both
// pagination and display. A byte may fall inside a multibyte scalar.
function locate(text: string, target: number) {
  let byte = 0, line = 1, column = 1, page = 1, pageStart = 0, size = 0
  for (let start = 0; start < text.length;) {
    if (size >= pageSize) {
      page++
      pageStart = byte
      size = 0
    }
    const code = text.codePointAt(start)!
    const pair = code === 13 && text.charCodeAt(start + 1) === 10
    const end = start + (pair || code > 0xffff ? 2 : 1)
    byte += pair ? 2 : code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4
    if (target < byte) return { start, end, line, column, page, pageStart }
    if (code === 13 || code === 10) { line++; column = 1 }
    else column++
    size += pair ? 2 : 1
    start = end
  }
  if (target === byte) return { start: text.length, end: text.length, line, column, page, pageStart }
}

// A review page has no preceding text. After its first newline the column
// is exact. Before that, allow only a possible suffix of the preceding pages.
function fitsPage(d: ExportDifference, at: NonNullable<ReturnType<typeof locate>>) {
  const prior = (d.page - 1) * pageSize
  const lines = d.line - at.line
  if (at.page !== 1 || lines < 0 || lines > prior) return false
  if (at.line > 1) return d.column === at.column
  const columns = d.column - at.column
  return lines === 0 ? columns === prior : columns >= 0 && columns <= prior - lines
}

export function differencePosition(preview: ExportPreview): { index: number; page: number } | undefined {
  const { difference: d, verbatim, existingDigest, items } = preview
  if (!d || !verbatim || !preview.conflict || !existingDigest || existingDigest === verbatim.sha256 ||
      !['changed', 'existingShorter', 'existingLonger'].includes(d.kind) ||
      typeof d.chapterId !== 'string' || !d.chapterId || !positive(d.page) || !positive(d.line) || !positive(d.column) ||
      !Number.isSafeInteger(d.byteOffset) || !Number.isSafeInteger(d.pageStartByte) || d.pageStartByte < 0) return
  const index = items.findIndex(item => item.chapterId === d.chapterId)
  if (index < 0 || items.some((item, i) => i !== index && item.chapterId === d.chapterId)) return
  const eof = d.kind === 'existingLonger'
  const offset = d.byteOffset - d.pageStartByte
  const prior = (d.page - 1) * pageSize
  const before = items.slice(0, index).reduce((n, item) => n + item.characters, 0)
  const after = preview.characters - before - items[index].characters
  if (eof ? d.byteOffset !== verbatim.bytes || index !== items.length - 1 : d.byteOffset >= verbatim.bytes) return
  if (offset < 0 || offset > pageSize * 4 - (eof ? 0 : 1) || prior > d.pageStartByte - before ||
      (index === 0 && d.pageStartByte > prior * 4) || verbatim.bytes - d.byteOffset < after + (eof ? 0 : 1) ||
      d.line - 1 + d.column - 1 > prior + Math.min(offset, pageSize - (eof ? 0 : 1)) ||
      (eof && !offset && (d.page !== 1 || items[index].characters !== 0))) return

  // Check page alignment, chapter order and any available coordinates against
  // the literal native sample, before any display normalization takes place.
  const sample = encoder.encode(preview.sample)
  if (d.pageStartByte <= sample.length) {
    if ((sample[d.pageStartByte] & 0xc0) === 0x80 ||
        (d.page > 1 && sample[d.pageStartByte - 1] === 13 && sample[d.pageStartByte] === 10)) return
    const seen = nonWhitespace(decoder.decode(sample.subarray(0, d.pageStartByte)))
    if (seen < before || seen > before + Math.min(prior, items[index].characters)) return
    if (d.byteOffset <= sample.length) {
      const prefix = index === 0 ? preview.sample : decoder.decode(sample.subarray(d.pageStartByte))
      const matches = (suffix: string) => {
        const at = locate(prefix + suffix, index === 0 ? d.byteOffset : offset)
        if (!at || nonWhitespace(prefix.slice(0, at.end)) > before + items[index].characters - (index ? seen : 0)) return false
        return index === 0 ? at.page === d.page && at.pageStart === d.pageStartByte &&
          at.line === d.line && at.column === d.column : fitsPage(d, at)
      }
      // At the exact edge of a truncated sample the next scalar starts a
      // fresh page if needed, except when an unseen LF extends the final CR.
      const edge = preview.truncated && d.byteOffset === sample.length
      if (!matches(edge ? ' ' : '') && !(edge && prefix.endsWith('\r') && matches('\n'))) return
    }
  }
  return { index, page: d.page }
}

export function differenceRange(preview: ExportPreview, page: ReviewPage): { start: number; end: number } | undefined {
  const position = differencePosition(preview)
  const d = preview.difference
  if (!position || !d || page.chapterId !== d.chapterId || page.order !== position.index + 1 ||
      page.sourceHash !== preview.sourceHash || page.page !== d.page || !positive(page.pages) || page.page > page.pages ||
      typeof page.text !== 'string' || page.text.length > pageSize * 2 || /[\uD800-\uDFFF]/u.test(page.text)) return
  const at = locate(page.text, d.byteOffset - d.pageStartByte)
  if (!at || !fitsPage(d, at) || (at.start === at.end) !== (d.kind === 'existingLonger')) return
  const item = preview.items[position.index]
  const visible = nonWhitespace(page.text)
  if (visible > item.characters || (page.pages === 1 && visible !== item.characters)) return
  const bytes = encoder.encode(page.text)
  const left = preview.verbatim!.bytes - d.pageStartByte - bytes.length
  const remaining = page.pages - page.page
  const after = preview.items.slice(position.index + 1).reduce((n, other) => n + other.characters, 0)
  if (left < after + (remaining ? (remaining - 1) * pageSize + 1 : 0) ||
      (!remaining && position.index === preview.items.length - 1 && left !== 0)) return
  const sample = encoder.encode(preview.sample)
  if (page.page > 1 && sample[d.pageStartByte - 1] === 13 && bytes[0] === 10) return
  for (let i = 0; i < bytes.length && d.pageStartByte + i < sample.length; i++) {
    if (bytes[i] !== sample[d.pageStartByte + i]) return
  }
  return { start: at.start, end: at.end }
}
