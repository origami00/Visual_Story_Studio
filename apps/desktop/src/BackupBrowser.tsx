import { useLayoutEffect, useMemo, useRef, type KeyboardEvent } from 'react'
import type { BackupEntry } from './backupApi'
import { allBackups, filterBackups, localTime, pageSize, schemaLabel, sizeLabel, verification, type BackupFilters } from './backupCatalog'

type Props = {
  entries: BackupEntry[]
  loaded: boolean
  locked: boolean
  ready: boolean
  selection?: string
  filters: BackupFilters
  onFilters: (filters: BackupFilters) => void
  onSelect: (id?: string) => void
  onRefresh: () => void
  onCreate: () => void
  onImport: () => void
  onVerify: (entry: BackupEntry) => void
  onRestore: (entry: BackupEntry) => void
}

function Status({ entry }: { entry: BackupEntry }) {
  return <span className={'backup-verification ' + entry.verification}>{verification[entry.verification]}</span>
}

export function BackupBrowser(props: Props) {
  const { entries, loaded, locked, ready, selection, filters, onSelect } = props
  const rows = useMemo(() => filterBackups(entries, filters), [entries, filters])
  const schemas = useMemo(() => Array.from(new Set(entries.map(row => row.schema))).sort((a, b) => b - a), [entries])
  const index = selection === undefined ? 0 : rows.findIndex(row => row.id === selection)
  const selected = rows[index]
  const page = Math.floor(Math.max(index, 0) / pageSize)
  const start = page * pageSize
  const list = useRef<HTMLUListElement>(null)
  const focusList = useRef(false)

  useLayoutEffect(() => {
    const row = list.current?.querySelector<HTMLButtonElement>('button[aria-selected=true]')
    if (focusList.current) row?.focus({ preventScroll: true })
    focusList.current = false
    row?.scrollIntoView({ block: 'nearest' })
  }, [selected, index])

  function filter(change: Partial<BackupFilters>) {
    const next = { ...filters, ...change }
    props.onFilters(next)
    // Explicit filtering can pick the first match. A background change or
    // refresh must never silently substitute a different backup.
    onSelect(selection && selected && filterBackups([selected], next).length ? selected.id : undefined)
  }
  function goTo(position: number) {
    const next = rows[Math.max(0, Math.min(position, rows.length - 1))]
    if (next && !locked) {
      if (selected?.id === next.id) list.current?.querySelector<HTMLButtonElement>('button[aria-selected=true]')?.focus()
      else { focusList.current = true; onSelect(next.id) }
    }
  }
  function navigate(event: KeyboardEvent, position: number) {
    if (event.nativeEvent.isComposing || event.keyCode === 229) return
    const keys: Record<string, number> = {
      ArrowUp: position - 1, ArrowDown: position + 1, Home: 0, End: rows.length - 1,
      PageUp: position - pageSize, PageDown: position + pageSize,
    }
    if (Object.hasOwn(keys, event.key)) {
      event.preventDefault()
      goTo(keys[event.key])
    }
  }
  return <section className="backup-browser" aria-label="备份清单">
    <div className="backup-heading">
      <h3>备份清单 <span className="backup-count" aria-live="polite">{rows.length} / {entries.length}</span></h3>
      <div className="actions">
        <button disabled={locked} onClick={props.onRefresh}>刷新</button>
        <button disabled={locked || !ready} onClick={props.onImport}>校验已有备份目录</button>
        <button className="primary" disabled={locked || !ready} onClick={props.onCreate}>立即备份</button>
      </div>
    </div>
    <div className="backup-filters">
      <input type="search" aria-label="查找备份" placeholder="查找路径、日期或备份 ID" value={filters.query}
        disabled={locked} onChange={e => filter({ query: e.target.value })} />
      <select aria-label="校验状态" value={filters.status} disabled={locked}
        onChange={e => filter({ status: e.target.value as BackupFilters['status'] })}>
        <option value="">全部状态</option>
        {Object.entries(verification).map(([value, title]) => <option key={value} value={value}>{title}</option>)}
      </select>
      <select aria-label="备份版本" value={filters.schema} disabled={locked} onChange={e => filter({ schema: e.target.value })}>
        <option value="">全部版本</option>
        {filters.schema && !schemas.includes(Number(filters.schema)) &&
          <option value={filters.schema}>版本 {schemaLabel(Number(filters.schema))}</option>}
        {schemas.map(schema => <option key={schema} value={schema}>版本 {schemaLabel(schema)}</option>)}
      </select>
      <select aria-label="排序方式" value={filters.order} disabled={locked}
        onChange={e => filter({ order: e.target.value as BackupFilters['order'] })}>
        <option value="newest">最新优先</option><option value="oldest">最早优先</option>
        <option value="largest">从大到小</option><option value="smallest">从小到大</option>
      </select>
      <button disabled={locked} onClick={() => filter(allBackups)}>重置</button>
    </div>
    {rows.length === 0 ? loaded && <p className="backup-empty">{entries.length
      ? '没有符合条件的备份，请调整筛选条件或重置。' : '此项目暂无备份记录。可以立即备份，或校验已有备份目录。'}</p> :
      <div className="backup-results">
        <div className="backup-list">
          <ul ref={list} className="backup-entries" role="listbox" aria-label="备份记录">
            {rows.slice(start, start + pageSize).map((entry, offset) =>
              <li key={entry.id} role="presentation">
                <button className="backup-row" role="option" aria-selected={entry.id === selected?.id}
                  aria-posinset={start + offset + 1} aria-setsize={rows.length} data-backup-id={entry.id}
                  tabIndex={entry === selected || !selected && offset === 0 ? 0 : -1}
                  title={entry.path} disabled={locked} onClick={() => onSelect(entry.id)}
                  onKeyDown={e => navigate(e, start + offset)}>
                  <span className="backup-heading"><strong>{localTime(entry.createdAt)}</strong><Status entry={entry} /></span>
                  <span className="backup-summary">版本 {schemaLabel(entry.schema)} · {sizeLabel(entry.bytes)} · {entry.id.slice(-8)}</span>
                  <span className="backup-row-path" dir="ltr">{entry.path}</span>
                </button>
              </li>)}
          </ul>
          {rows.length > pageSize && <div className="backup-heading backup-pages">
            <button disabled={locked || !page} onClick={() => goTo(start - pageSize)}>上一页</button>
            <span>第 {page + 1} / {Math.ceil(rows.length / pageSize)} 页</span>
            <button disabled={locked || start + pageSize >= rows.length} onClick={() => goTo(start + pageSize)}>下一页</button>
          </div>}
        </div>
        <section className="backup-details" aria-label="备份详情">
          {selected ? <>
            <div className="backup-fields" key={selected.id} tabIndex={0}>
              <div className="backup-heading"><h3>备份详情</h3><Status entry={selected} /></div>
              <dl>
                <dt>本地时间</dt><dd>{localTime(selected.createdAt)}</dd>
                <dt>数据版本</dt><dd>{schemaLabel(selected.schema)}</dd>
                <dt>内容大小</dt><dd><small title={selected.bytes.toLocaleString() + ' 字节'}>
                  {sizeLabel(selected.bytes)} · {selected.files.toLocaleString()} 个文件</small></dd>
                <dt>备份 ID</dt><dd>{selected.id}</dd>
              </dl>
              <p className="backup-path" dir="ltr">{selected.path}</p>
            </div>
            <div className="backup-operation">
              <p>{!ready ? '清单待刷新，暂时无法操作。' : selected.verification === 'verified'
                ? '还原前会再次校验备份。' : '请先校验，校验通过后才能还原。'}</p>
              <div className="actions">
                <button disabled={locked || !ready} onClick={() => props.onVerify(selected)}>校验</button>
                <button className="primary" disabled={locked || !ready || selected.verification !== 'verified'}
                  onClick={() => props.onRestore(selected)}>还原到独立位置</button>
              </div>
            </div>
          </> : <p className="backup-empty">原备份已不在当前列表中。请选择一条备份记录。</p>}
        </section>
      </div>}
  </section>
}
