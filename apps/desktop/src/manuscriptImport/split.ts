import { chapterTitleError, trimChapterTitle } from '../chapterLabels'

export interface ImportChapter { title: string; text: string }
export type SplitMode = 'single' | 'chinese' | 'markdown'
export const chapterLimit = 2_000
export const sourceLimit = 8 * 1024 * 1024

export interface Heading {
  start: number
  after: number
  line: number
  title: string | null
}

export type Scan = { headings: Heading[] } | { error: string }
export type ScanRequest = { text: string; mode: SplitMode; level: number }

export function sourceError(text: string, mode: 'import' | 'compare' = 'import') {
  if (text.length > sourceLimit || new TextEncoder().encode(text).length > sourceLimit)
    return mode === 'compare' ? '对照稿超过 8 MiB，请选择较小的稿件。' : '原稿超过 8 MiB，请分批导入。'
  if (/[\u0000\p{Cs}]/u.test(text)) return '原稿含空字符或不完整的 Unicode 字符，请先检查原稿。'
  // Match the native file decoder. Tab, CR and LF are the only allowed Cc.
  if (/[\u0001-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f\ufffe\uffff]/u.test(text))
    return '原稿含不支持的控制字符或无效文字，请先检查原稿。'
  if (mode === 'import' && !/[^\p{White_Space}\ufeff]/u.test(text)) return '原稿只有空白，请先添加正文。'
  return ''
}

// Require a break after the chapter marker. In running prose, “第一章的结尾”
// is a reference, not a chapter boundary. Never run user-supplied patterns.
const chinese = /^(?:第[ \t　]*[0-9０-９〇零一二两三四五六七八九十百千万亿廿卅壹贰叁肆伍陆柒捌玖拾佰仟萬億]+[ \t　]*[章回卷节部篇]|卷[0-9０-９〇零一二三四五六七八九十百千]+|序章|序言|序幕|序|楔子|引子|前言|前记|尾声|后记|终章|终幕|番外[0-9０-９〇零一二三四五六七八九十]*)(?=$|[\p{White_Space}：:·、.．—\-｜|（(【《])/u
const atx = /^ {0,3}(#{1,6})(?:[ \t]|$)/u
const fence = /^ {0,3}(`{3,}|~{3,})/u

function markdownTitle(line: string, level: number) {
  const match = atx.exec(line)
  if (!match || level && match[1].length !== level) return
  const value = line.slice(match[0].length).trim()
  let end = value.length
  while (end && value[end-1] === '#') end--
  // Closing hashes need a separator. Keep names such as “C#” intact.
  return end < value.length && (!end || /[ \t]/u.test(value[end-1]))
    ? value.slice(0,end).trimEnd() : value
}

// Only send boundaries and bounded title suggestions back from the worker.
// Offsets refer to the original UTF-16 string, never an LF-normalized copy.
export function scanHeadings({text, mode, level}: ScanRequest): Scan {
  const headings: Heading[] = []
  if (mode === 'single') return {headings}
  let open = ''
  let start = 0, line = 1
  for (let i = 0; i <= text.length; i++) {
    const code = text.charCodeAt(i)
    if (i < text.length && code !== 10 && code !== 13) continue
    const end = i
    if (code === 13 && text.charCodeAt(i+1) === 10) i++
    const after = Math.min(text.length, i+1)
    if (end > start) {
      const row = text.slice(start === 0 && text[0] === '\ufeff' ? 1 : start, end)
      const marker = fence.exec(row)
      if (marker) {
        const run = marker[1]
        const rest = row.slice(marker[0].length)
        if (!open) {
          if (run[0] !== '`' || !rest.includes('`')) open = run
        } else if (run[0] === open[0] && run.length >= open.length && !/[^ \t]/u.test(rest)) open = ''
      } else if (!open) {
        const trimmed = mode === 'chinese' ? trimChapterTitle(row) : ''
        const title = mode === 'markdown' ? markdownTitle(row,level) : chinese.test(trimmed) ? trimmed : undefined
        if (title !== undefined) {
          // Allow one excess boundary to be merged. Never present a truncated
          // catalog as a complete plan, even on a file of millions of headings.
          if (headings.length > chapterLimit) return {error:'识别出的标题超过 2,000 行，请调整分章方式或分批导入。'}
          headings.push({start, after, line, title:title.length > 200 ? null : title})
        }
      }
    }
    line++
    start = after
  }
  return {headings}
}

export interface Part extends ImportChapter {
  key: number // original heading offset, or a negative key for an unmarked part
  line: number
  empty: boolean
  overlong: boolean
  headingEnd?: number // in this part, only when the heading is retained
}

export function partition(text: string, headings: Heading[], ignored: readonly number[], keep: boolean): Part[] {
  const omit = new Set(ignored)
  const selected = headings.filter(h => !omit.has(h.start))
  if (!selected.length) return [{key:-1, line:1, title:'第一章', text, empty:false, overlong:false}]
  const parts: Part[] = []
  const prefix = text.slice(0,selected[0].start)
  const preface = /[^\p{White_Space}\ufeff]/u.test(prefix)
  if (preface) parts.push({key:-2, line:1, title:'序言', text:prefix, empty:false, overlong:false})
  for (const [i,h] of selected.entries()) {
    const end = selected[i+1]?.start ?? text.length
    const content = text.slice(h.after,end)
    // Leading blank lines belong to the first chapter. Every other retained
    // character stays on its original side of a boundary, including lone CRs.
    const leading = !i && !preface ? prefix : ''
    parts.push({
      key:h.start, line:h.line, title:h.title ?? '', overlong:h.title === null,
      empty:!/[^\p{White_Space}\ufeff]/u.test(content),
      headingEnd:keep ? leading.length + h.after - h.start : undefined,
      text:leading + (keep ? text.slice(h.start,end) : content),
    })
  }
  return parts
}

export function importTitleError(input: string) {
  if (!/[^\p{White_Space}\ufeff]/u.test(input)) return '请输入章节名称。'
  return /[\ufffe\uffff]/u.test(input) ? '章节名称不能包含无效字符。' : chapterTitleError(input)
}

export function planChapters(parts: Part[], names: ReadonlyMap<number,string>, keep: boolean) {
  const counts = new Map<string,number>()
  const rows = parts.map(part => {
    const input = names.get(part.key) ?? part.title
    const title = trimChapterTitle(input)
    const error = part.overlong && !input ? '原标题过长，请改名或并回正文。'
      : importTitleError(input)
    counts.set(title,(counts.get(title) ?? 0) + 1)
    return {...part,input,title,error,onlyTitle:part.empty && !!part.headingEnd}
  })
  const invalid = rows.findIndex(row => !!row.error)
  const headings = rows.filter(row => row.key >= 0).length
  const empty = rows.filter(row => row.empty).length
  const onlyTitles = rows.filter(row => row.onlyTitle).length
  const duplicates = rows.filter(row => row.title && counts.get(row.title)! > 1).length
  const problem = rows.length > chapterLimit ? '最多 2,000 章，请将后续章节并回前文。'
    : !keep && empty === rows.length ? '移除标题行后整篇为空，请保留标题行。'
    : invalid >= 0 ? '第 ' + (invalid+1) + ' 章的名称需要修改。' : ''
  const chapters: ImportChapter[] | null = problem ? null : rows.map(({title,text}) => ({title,text}))
  return {rows,counts,invalid,headings,empty,onlyTitles,duplicates,problem,chapters}
}

// Bound DOM size even for a single eight-megabyte paragraph. Adjacent
// windows share exactly the same cut, with no split CRLF or surrogate pair.
const pageSize = 1_600
export function chapterPage(text: string, index: number) {
  const pages = Math.max(1,Math.ceil(text.length/pageSize))
  const page = Math.max(0,Math.min(index,pages-1))
  function cut(n: number) {
    const i = Math.min(n * pageSize,text.length)
    return /[\udc00-\udfff]/u.test(text.charAt(i)) || text[i] === '\n' && text[i-1] === '\r' ? i-1 : i
  }
  return {page,pages,text:text.slice(cut(page),cut(page+1))}
}
