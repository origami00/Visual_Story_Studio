import { useState } from 'react'
import type { MediaCatalog, MediaEntry } from './api'

const recordedStatus: Record<MediaEntry['recordedStatus'], string> = {
  available: '可用', missing: '缺失', hash_mismatch: '指纹不符', unverified: '未核验',
}

type Props = {
  catalog?: MediaCatalog
  selected?: MediaEntry
  preview?: string
  busy: boolean
  onSelect: (entry: MediaEntry) => void
  onMore: () => void
}

function Preview({ src, alt }: { src: string; alt: string }) {
  const [broken, setBroken] = useState(false)
  return broken
    ? <p role="alert">此图片无法解码，原件仍保留在副本中。</p>
    : <img className="preservation-media-preview" src={src} alt={alt} onError={() => setBroken(true)} />
}

export function PreservedMedia({ catalog, selected, preview, busy, onSelect, onMore }: Props) {
  return <div className="preservation-grid preservation-media">
    <aside aria-label="保全图片版本">
      <h2>图片版本</h2>
      {catalog && !catalog.items.length && <p>此副本没有可列出的图片记录。</p>}
      {catalog?.items.map(item => <button type="button" key={item.cursor} disabled={busy}
        aria-pressed={item.cursor === selected?.cursor} onClick={() => onSelect(item)}>
        <bdi>{item.title}</bdi> · {item.version === null ? '旧版素材记录' : `v${item.version}`}
      </button>)}
      {catalog?.nextAfter && <button type="button" disabled={busy} onClick={onMore}>加载更多图片版本</button>}
    </aside>
    <section aria-label="保全图片详情">
      <h2>{selected ? <bdi>{selected.title}</bdi> : '选择图片版本'}</h2>
      {selected && <>
        <dl>
          <div><dt>固定版本</dt><dd>{selected.version === null ? '旧版素材记录' : `v${selected.version}`}</dd></div>
          <div><dt>原文件名</dt><dd><bdi>{selected.sourceName}</bdi></dd></div>
          <div><dt>保全时登记状态</dt><dd>{recordedStatus[selected.recordedStatus]}</dd></div>
          <div><dt>大小</dt><dd>{selected.size.toLocaleString()} 字节</dd></div>
          <div><dt>SHA-256</dt><dd className="preservation-media-hash" dir="ltr">{selected.sha256}</dd></div>
        </dl>
        {preview && <Preview key={selected.cursor} src={preview}
          alt={`${selected.title} · ${selected.version === null ? '旧版素材' : `v${selected.version}`}`} />}
        {!selected.canPreview && <p>此格式或大小超出图片预览范围，原件仍保留在副本中。</p>}
      </>}
    </section>
  </div>
}
