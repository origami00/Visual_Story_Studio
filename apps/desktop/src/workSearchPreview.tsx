import type { WorkSearchCount, WorkSearchHit, WorkSearchSnapshot } from './workSearch'
import { selectedInChapter, selectChapters, type WorkSelection } from './workSearchSelection'

interface ChapterProps {
  snapshot: WorkSearchSnapshot
  count: WorkSearchCount
  selection: WorkSelection
  change: (next: WorkSelection) => void
  disabled: boolean
  selectedCount: number
  selectedChapters: number
}

export function ChapterScope({snapshot, count, selection, change, disabled, selectedCount, selectedChapters}: ChapterProps) {
  const labels = new Map(snapshot.chapters.map((chapter, i) => [chapter.id, {number: i + 1, title: chapter.title}]))
  return <fieldset className="work-search-scope" disabled={disabled}>
    <legend>替换范围（已选 {selectedChapters} 章 / {selectedCount} 处）</legend>
    <div className="work-search-toolbar">
      <span className="form-hint">勾选章节可选中全章，也可在下方逐处勾选。</span>
      <button type="button" onClick={() => change(selectChapters(new Map(), count.chapters.map(c => c.chapterId), true))}>
        选择全部命中章节
      </button>
      <button type="button" disabled={!selectedCount} onClick={() => change(new Map())}>清空选择</button>
    </div>
    <div className="work-search-chapters">{count.chapters.map(({chapterId, count: total}) => {
      const chapter = labels.get(chapterId)!
      const selected = selectedInChapter(selection, chapterId, total)
      const partial = selected > 0 && selected < total
      return <label key={chapterId}>
        <input type="checkbox" checked={selected === total} ref={el => { if (el) el.indeterminate = partial }}
          aria-label={chapter.title + ' ' + total + ' 处'}
          aria-description={'第 ' + chapter.number + ' 章，已选 ' + selected + ' 处。勾选以选中全章。'}
          onChange={event => change(selectChapters(selection, [chapterId], event.target.checked))}/>
        <small>第 {chapter.number} 章</small><span title={chapter.title}>{chapter.title}</span>
        <small>{selected ? '已选 ' + selected + ' / ' : ''}{total} 处</small>
      </label>
    })}</div>
  </fieldset>
}

interface PreviewProps {
  hit: WorkSearchHit
  replacement: string
  selected: boolean
  disabled: boolean
  choose?: (checked: boolean) => void
  locate: () => void
}

export function HitPreview({hit, replacement, selected, disabled, choose, locate}: PreviewProps) {
  const place = '第 ' + hit.chapterNumber + ' 章第 ' + hit.ordinal + ' 处'
  return <article data-selected={selected}>
    <header>
      {choose && <label>
        <input type="checkbox" checked={selected} disabled={disabled} aria-label={'选择' + place}
          onChange={e => choose(e.target.checked)}/>
        {place}
      </label>}
      {!choose && <span>{place}</span>}
      <strong>{hit.chapterTitle}</strong>
      <span>第 {hit.line} 行 · 第 {hit.column} 列</span>
      {choose && <button type="button" disabled={disabled} onClick={locate}>定位正文</button>}
    </header>
    <p><small>原文</small>
      <span>{hit.before.replaceAll('\n', '↵ ')}<mark>{hit.match}</mark>{hit.after.replaceAll('\n', '↵ ')}</span>
    </p>
    <p><small>{selected ? '此处替换后' : '如选中'}</small><span><ins>{replacement || <em>删除</em>}</ins></span></p>
  </article>
}
