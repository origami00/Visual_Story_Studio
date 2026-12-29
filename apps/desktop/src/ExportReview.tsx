import { Fragment, type RefObject, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { exportApi, type ExportPreview, type ExportRequest, type ReviewPage } from './exportApi'
import { differenceRange } from './exportDifference'
import { checkedPage, type reviewCatalog, type ReviewPosition } from './exportProof'
import './export-review.css'

type Catalog = ReturnType<typeof reviewCatalog>
type Target = ReviewPosition & { locate?: boolean }
const rowsPerPage = 30

// A lone CR in a DOM text node does not start a new visual line in
// Chromium. Leave the original bytes in the native preview and receipt.
export function ExportText({ text }: { text: string }) {
  return <>{text.replace(/\r(?!\n)/gu, '\n').split('\f').map((part, i) => <Fragment key={i}>
    {i > 0 && <span className="export-review-break" aria-label="分页符">{'\f'}</span>}{part}
  </Fragment>)}</>
}

// Preserve the review's copyable text. Even a byte inside a scalar (or the
// LF of a CRLF) highlights the entire character in the author's own draft.
const invisible = /^[\p{White_Space}\p{Cc}\p{Cf}\p{Mark}]+$/u
function MarkedText({ text, start, end }: { text: string; start: number; end: number }) {
  const part = text.slice(start, end)
  return <>
    <ExportText text={text.slice(0, start)} />
    <mark data-testid="export-difference-mark" className="export-difference-mark"
      data-point={!part ? 'end' : invisible.test(part) ? 'space' : undefined}><ExportText text={part} /></mark>
    <ExportText text={text.slice(end)} />
  </>
}

function differenceHint(part: string) {
  switch (part) {
    case '\r\n': return '换行 CRLF'
    case '\r': return '换行 CR'
    case '\n': return '换行 LF'
    case '\f': return '分页符'
    case '\t': return '制表符'
    case ' ': return '半角空格'
    case '　': return '全角空格'
    default: return invisible.test(part)
      ? '特殊字符 U+' + part.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')
      : <>本次正文此处为「<bdi>{part}</bdi>」。</>
  }
}

export function useExportReview(request: ExportRequest, preview: ExportPreview | undefined) {
  const [position, setPosition] = useState<Target>()
  const query = useMemo(() => position && preview && preview.items[position.index] ? { request, preview, position } : null,
    [position, request, preview])
  const [answer, setAnswer] = useState<{ query: typeof query; page?: ReviewPage; error?: string }>()
  useEffect(() => {
    if (!query) return
    let current = true
    const timer = window.setTimeout(async () => {
      try {
        const { request, preview, position } = query
        const result = await exportApi.review(request, {
          sourceHash: preview.sourceHash, chapterId: preview.items[position.index].chapterId, page: position.page,
        })
        if (current) setAnswer({ query, page: checkedPage(result, preview, position) })
      } catch (cause) {
        if (current) setAnswer({ query, error: cause instanceof Error ? cause.message : '无法读取核对片段。' })
      }
    }, 100)
    return () => { current = false; window.clearTimeout(timer) }
  }, [query])
  return { position, setPosition, ...(query && answer?.query === query ? answer : {}) }
}

interface Props {
  list: RefObject<HTMLDivElement | null>
  jumpButton: RefObject<HTMLButtonElement | null>
  catalog: Catalog
  preview: ExportPreview
  folder?: string
  request: ExportRequest
  position: Target
  page?: ReviewPage
  error?: string
  locked: boolean
  composing: boolean
  edit?: () => void
  change: (position: ReviewPosition) => void
  retry: () => void
}

export function ExportReview({ list, jumpButton, catalog, preview, folder, request, position, page, error, locked, composing, edit, change, retry }: Props) {
  const { rows, empty, duplicates } = catalog
  const { index } = position
  const item = rows[index]
  const { format, split } = request.options
  const text = useRef<HTMLPreElement>(null)
  const retryEdit = useRef<HTMLButtonElement | null>(null)
  const listId = useId()
  const infoId = useId()
  const range = useMemo(() => page && differenceRange(preview, page), [page, preview])
  const difference = range && preview.difference
  const [number, setNumber] = useState(String(index + 1))
  const [expanded, setExpanded] = useState(false)
  const order = number.trim().normalize('NFKC')
  const valid = /^\d+$/.test(order) && Number(order) > 0 && Number(order) <= rows.length
  const first = Math.floor(index / rowsPerPage) * rowsPerPage

  useLayoutEffect(() => {
    const box = list.current
    const row = box?.querySelector<HTMLElement>('[aria-selected=true]')
    if (box && document.activeElement === document.body) box.focus()
    if (box && row) {
      if (row.offsetTop < box.scrollTop) box.scrollTop = row.offsetTop
      else if (row.offsetTop + row.offsetHeight > box.scrollTop + box.clientHeight)
        box.scrollTop = row.offsetTop + row.offsetHeight - box.clientHeight
    }
  }, [index, list])
  useLayoutEffect(() => {
    if (position.locate) {
      setNumber(String(position.index + 1))
      setExpanded(false)
    }
  }, [position])
  useLayoutEffect(() => {
    const body = text.current
    if (!page || !body) return
    const mark = body.querySelector('mark')
    // Don't steal focus from someone who moved on while the page loaded.
    if (position.locate && mark && document.activeElement === jumpButton.current) {
      body.focus({ preventScroll: true })
      mark.scrollIntoView({ block: 'center', inline: 'nearest' })
    } else {
      body.scrollTop = position.page === null ? body.scrollHeight : 0
    }
  }, [page, position, jumpButton])
  // A successful return unmounts this view. On failure the alert can shrink
  // the preview, so keep the marked letter visible and Enter ready to retry.
  useLayoutEffect(() => {
    const button = retryEdit.current
    if (!button || locked) return
    retryEdit.current = null
    if (!button.isConnected || (document.activeElement !== document.body &&
        document.activeElement !== button && document.activeElement !== button.closest('dialog'))) return
    button.focus({ preventScroll: true })
    text.current?.querySelector('mark')?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  })

  function select(next: number) {
    if (locked || composing || next < 0 || next >= rows.length) return
    setExpanded(false)
    setNumber(String(next + 1))
    change({ index: next, page: 1 })
    list.current?.focus()
  }
  function cycle(matches: Catalog['rows']) {
    select((matches.find(row => row.index > index) ?? matches[0]).index)
  }
  function go(page: number | null) {
    if (!locked && !composing) change({ index, page })
  }
  // Native disabled would drop keyboard focus as soon as the page starts
  // loading. Inactive steps have no handler and are skipped when tabbing.
  function step(delta: -1 | 1) {
    const target = page && page.page + delta
    const enabled = page && target && target > 0 && target <= page.pages
    return <button type="button" aria-disabled={!enabled} tabIndex={enabled ? 0 : -1}
      onClick={enabled ? () => go(target) : undefined}>{delta < 0 ? '上一段' : '下一段'}</button>
  }
  const path = (preview.group ? preview.group + '\\' : '') + item.file
  return <fieldset className="export-body export-review" disabled={locked}>
    <section className="export-review-index" aria-label="交稿目录">
      <div className="export-review-title">
        <h3>交稿顺序</h3>
        <span>{rows.length} 章 · {preview.characters.toLocaleString()} 字符</span>
      </div>
      <div className="export-review-jump">
        <label>第<input aria-label="交稿序号" inputMode="numeric" value={number} maxLength={12}
          aria-invalid={!valid} onChange={event => setNumber(event.target.value)}
          onKeyDown={event => {
            if (event.key !== 'Enter' || composing || event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return
            event.preventDefault()
            if (valid) select(Number(order) - 1)
          }} />{split ? '份' : '章'}</label>
        <button type="button" disabled={!valid} onClick={() => select(Number(order) - 1)}>跳转</button>
      </div>
      {!valid && <small>请输入 1 至 {rows.length} 的交稿序号。</small>}
      {(empty.length > 0 || duplicates.length > 0) && <div className="export-review-flags">
        {!!empty.length && <button type="button" onClick={() => cycle(empty)}>下一空章 · {empty.length}</button>}
        {!!duplicates.length && <button type="button" onClick={() => cycle(duplicates)}>下一同名章 · {duplicates.length}</button>}
      </div>}
      <div ref={list} className="export-review-list" role="listbox" aria-label="按交稿顺序核对"
        tabIndex={locked ? -1 : 0} aria-disabled={locked} aria-activedescendant={listId + index}
        onKeyDown={event => {
          if (composing || event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229 ||
              event.altKey || event.ctrlKey || event.metaKey) return
          const moves: Record<string, number> = { ArrowDown: index + 1, ArrowUp: index - 1,
            Home: 0, End: rows.length - 1, PageUp: index - rowsPerPage, PageDown: index + rowsPerPage }
          if (Object.hasOwn(moves, event.key)) {
            event.preventDefault()
            select(Math.max(0, Math.min(rows.length - 1, moves[event.key])))
          }
        }}>
        {rows.slice(first, first + rowsPerPage).map(row => <div key={row.chapterId}
          id={listId + row.index} role="option" aria-selected={index === row.index}
          aria-posinset={row.index + 1} aria-setsize={rows.length} title={row.file}
          onClick={() => select(row.index)}>
          <span className="export-review-order">{row.index + 1}</span>
          <span className="export-review-name">{row.title || '无章名'}</span>
          <small>原第 {row.original} 章 · {row.characters ? row.characters.toLocaleString() + ' 字符' : '空章'}
            {row.duplicate && ' · 同名'}</small>
        </div>)}
      </div>
      {rows.length > rowsPerPage && <nav aria-label="交稿目录分页">
        <button type="button" disabled={!first} onClick={() => select(first - rowsPerPage)}>上一页</button>
        <small>{first / rowsPerPage + 1} / {Math.ceil(rows.length / rowsPerPage)}</small>
        <button type="button" disabled={first + rowsPerPage >= rows.length} onClick={() => select(first + rowsPerPage)}>下一页</button>
      </nav>}
    </section>
    <section className="export-review-detail" aria-label="交稿内容">
      <div className="export-review-meta" key={item.chapterId} tabIndex={0}>
        <div className="export-review-title">
          <h3 title={item.title}>第 {index + 1} {split ? '份' : '章'} · {item.title || '无章名'}</h3>
          <button type="button" aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
            {expanded ? '收起信息' : '完整信息'}
          </button>
        </div>
        <p>原第 {item.original} 章 · {item.characters.toLocaleString()} 个非空白字符
          {item.duplicate && ' · 同名章节'}{item.title && !request.options.includeChapter && ' · 未勾选章节名'}</p>
        <p className="export-review-file" data-testid="export-review-file" dir="ltr" title={path}>{path}</p>
        {expanded && <p className="export-review-destination">目标目录 · {folder || '尚未选择文件夹'}</p>}
        {!item.characters && <p className="export-review-empty">本章没有非空白正文，仍会按设置导出。</p>}
        <small>{request.options.separation === 'verbatim'
          ? '原样拼接正文 · 按所选顺序合成一个 TXT，章间不加字符。'
          : format === 'txt' || format === 'markdown'
          ? '按输出文本分段核对。' + (request.options.bom ? '导出的 TXT 文件含 UTF-8 BOM，此处不显示该标记。' : '')
          : '此处仅核对正文，字体、分页和版式请查看导出文件。'}</small>
      </div>
      {error ? <div className="export-review-failure">
        <p role="alert">{error}</p><button type="button" onClick={retry}>重新预览</button>
      </div> : page ? <>
        {range && difference && <div className="export-difference-info">
          <div id={infoId} role="status" data-testid="export-difference-info" data-kind={difference.kind}>
            <strong>首处差异</strong> · 第 {difference.byteOffset + 1} 字节 · 本章第 {difference.line} 行第 {difference.column} 列
            <span>{difference.kind === 'existingLonger' ? '本次正文到此结束，同名文件还有内容。'
              : difference.kind === 'existingShorter' ? '同名文件到此结束，本次正文还有内容。'
              : differenceHint(page.text.slice(range.start, range.end))}</span>
          </div>
          {edit && <button type="button" data-testid="export-edit-difference" disabled={composing}
            title="关闭导出，回到差异所在位置。不会替换同名文件。"
            onClick={event => { retryEdit.current = event.currentTarget; edit() }}>回正文修改</button>}
        </div>}
        <pre ref={text} tabIndex={0} aria-label="核对正文" aria-describedby={difference ? infoId : undefined}
          data-testid="export-review-text">
          {range ? <MarkedText text={page.text} {...range} /> : <ExportText text={page.text} />}
        </pre>
      </>
        : <p role="status">正在核对已保存的正文…</p>}
      <nav aria-label="本章片段">
        <button type="button" onClick={() => go(1)} disabled={!!error}>章首</button>
        {step(-1)}
        <small role="status">{page ? page.page + ' / ' + page.pages : '…'}</small>
        {step(1)}
        <button type="button" onClick={() => go(null)} disabled={!!error}>章末</button>
      </nav>
    </section>
  </fieldset>
}
