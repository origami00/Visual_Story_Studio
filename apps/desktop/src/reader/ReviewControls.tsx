import { Icon } from '../Icons'
import { categories, type Annotation, type Kind } from './annotationApi'
import { pageSize, statusLabel, type ChapterDirectory, type ReviewFilter } from './review'

export const noteKinds = (Object.keys(categories) as Kind[]).filter(kind => kind !== 'bookmark')

export function excerpt(value: string) {
  const first = value.slice(0, 120).replace(/\s+/gu, ' ').trim()
  return value.length > 120 ? first.replace(/[\uD800-\uDBFF]$/u, '') + '…' : first
}

interface Filters {
  filter: ReviewFilter
  change: (patch: Partial<ReviewFilter>) => void
  reset: () => void
  counts: { total: number; open: number; resolved: number }
  locked: boolean
}
export function ReviewControls({ filter, change, reset, counts, locked }: Filters) {
  const { total, open, resolved } = counts
  const notes = open + resolved
  const canReview = filter.group !== 'bookmark' && filter.group !== 'dismissed'
  return <div className="an-controls" inert={locked}>
    <div className="an-find">
      <div role="group" aria-label="校阅范围" className="an-tabs">
        <button aria-pressed={filter.scope === 'book'} onClick={() => change({ scope: 'book' })}>全书</button>
        <button aria-pressed={filter.scope === 'chapter'} onClick={() => change({ scope: 'chapter' })}>本章</button>
      </div>
      <label className="an-search">
        <Icon name="search" size={14}/>
        <input type="search" placeholder="搜索章名、批注或原文" aria-label="搜索标记"
          value={filter.query} onChange={e => change({ query: e.target.value })}/>
      </label>
      <select aria-label="筛选标记" value={filter.group}
        onChange={e => change({ group: e.target.value as ReviewFilter['group'] })}>
        <option value="active">全部标记</option><option value="bookmark">书签</option>
        <option value="note">批注</option><option value="lost">待定位</option>
        <option value="archived">归档章节</option><option value="dismissed">已收起</option>
      </select>
      <select aria-label="筛选批注类别" disabled={filter.group === 'bookmark'} value={filter.kind}
        onChange={e => change({ kind: e.target.value as ReviewFilter['kind'] })}>
        <option value="all">全部类别</option>
        {noteKinds.map(kind => <option key={kind} value={kind}>{categories[kind]}</option>)}
      </select>
      <button className="an-reset" onClick={reset} title="重置筛选" aria-label="重置筛选"><Icon name="reset" size={14}/></button>
    </div>
    <div className="an-summary">
      {canReview ? <>
        <div role="group" aria-label="批注处理状态" className="an-tabs">
          <button aria-pressed={filter.status === 'all'} onClick={() => change({ status: 'all' })}>
            全部 <span>{total}</span>
          </button>
          <button aria-pressed={filter.status === 'open'} onClick={() => change({ status: 'open' })}>
            未处理 <span>{open}</span>
          </button>
          <button aria-pressed={filter.status === 'resolved'} onClick={() => change({ status: 'resolved' })}>
            已解决 <span>{resolved}</span>
          </button>
        </div>
        <div className="an-progress" title="仅统计当前范围和筛选内的批注，书签和已收起的标记不计入进度">
          {notes > 0 && <progress value={resolved} max={notes} aria-label="已解决批注"/>}
          <span>{notes ? '批注已解决 ' + resolved + ' / ' + notes : '当前范围没有批注'}</span>
        </div>
      </> : <span>{filter.group === 'bookmark' ? '书签' : '已收起'} · {total} 条</span>}
    </div>
  </div>
}

interface ReviewListProps {
  visible: Annotation[]
  chapters: ChapterDirectory
  index: number
  choose: (index: number) => void
  locked: boolean
  empty: string
}
export function ReviewList({ visible, chapters, index, choose, locked, empty }: ReviewListProps) {
  const from = Math.floor(index / pageSize) * pageSize
  const page = visible.slice(from, from + pageSize)
  return <div className="an-nav" inert={locked}>
    <div className="an-list scroll" role="group" aria-label="标记列表">
      {page.map((row, i) => {
        const label = chapters.get(row.chapterId)!.label
        const state = row.archived ? '章节已归档' : row.start === null ? '待重新定位' :
          row.kind === 'bookmark' && row.status === 'open' ? '' : statusLabel[row.status]
        return <button key={row.id} aria-pressed={index === from + i} tabIndex={index === from + i ? 0 : -1}
          onClick={() => choose(from + i)}>
          <span className="an-row-title">
            <b>{categories[row.kind]}</b>
            {state && <small data-tone={row.archived || row.start === null ? 'warning' : row.status}>{state}</small>}
          </span>
          <span className="an-clip an-row-text">{excerpt(row.body || row.quote)}</span>
          <span className="an-clip" title={label}>{label}</span>
        </button>
      })}
      {!page.length && <p className="an-empty">{empty}</p>}
    </div>
    {visible.length > pageSize && <div className="an-pages">
      <button disabled={!from} onClick={() => choose(from - pageSize)} aria-label="上一页" title="上一页">
        <Icon name="left" size={14}/>
      </button>
      <span>{from + 1}–{from + page.length} / {visible.length}</span>
      <button disabled={from + pageSize >= visible.length} onClick={() => choose(from + pageSize)}
        aria-label="下一页" title="下一页"><Icon name="right" size={14}/></button>
    </div>}
  </div>
}
