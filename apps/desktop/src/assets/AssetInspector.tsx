import { useState } from 'react'
import { Icon } from '../Icons'
import type { AssetEntry, AssetLibrary, AssetVersion } from './api'
import type { AssetEdit } from './AssetEditor'
import { AssetImage } from './AssetImage'
import { AssetPlayback } from './AssetPlayback'
import { playbackFormats, playbackLimit, type PlaybackMime } from './mediaPreview'
import { assetIcon, importDate, sizeLabel, statusNames, targetNames, typeName } from './display'
import { imageFormats } from './preview'

interface Props {
  projectId:string
  library:AssetLibrary
  asset:AssetEntry
  version?:AssetVersion
  selectVersion:(id:string)=>void
  edit:(draft:AssetEdit)=>void
  addVersion:()=>void
  restoreVersion:(versionId:string)=>void
  copyAttachment:()=>void
  workId:string
  ready:boolean
}
export function AssetInspector({projectId,library,asset,version,selectVersion,edit,addVersion,restoreVersion,copyAttachment,workId,ready}:Props) {
  const [tab,setTab] = useState<'source'|'references'>('source')
  const versions = library.versions.filter(v=>v.assetId===asset.id).sort((a,b)=>b.version-a.version)
  const references = library.references.filter(r=>r.assetId===asset.id)
  const source = version?.sourceName ?? asset.fileName
  const status = version?.availability ?? asset.availability
  const mime = version?.mimeType ?? asset.mimeType
  const available = status==='available' || status==='unverified'
  const canPreview = imageFormats.includes(mime) && available
  const canPlay = version && available && playbackFormats.has(mime) && version.fileSize <= playbackLimit
  function newReference() {
    const target = library.targets.find(t=>t.targetType==='work' && t.id===workId) ?? library.targets[0]
    if (target) edit({kind:'addReference',reference:{id:crypto.randomUUID(),assetId:asset.id,
      targetType:target.targetType,targetId:target.id,usageRole:'视觉参考'}})
  }
  return <aside data-entity-kind="assetVersion" data-entity-id={version?.id} className="asset-inspector" aria-label="资产详情">
    <div className="asset-meta-heading"><div><small>{typeName(asset)}</small><h2 data-search-field="title">{asset.title}</h2></div>
      <button type="button" disabled={!ready} className="ev-text-action" aria-label="编辑资产资料"
        onClick={()=>edit({kind:'updateAsset',id:asset.id,title:asset.title,description:asset.description})}><Icon name="pen" size={15}/></button></div>
    {asset.description && <p data-search-field="description" className="asset-description">{asset.description}</p>}
    <div className="asset-large-preview">{canPreview ?
      <AssetImage projectId={projectId} assetId={asset.id} versionId={version?.id} refreshKey={library.revision}
        alt={asset.title+' · '+source}/> : canPlay &&
      version ? <AssetPlayback key={[projectId,asset.id,version.id,library.revision].join(':')}
        binding={{projectId,assetId:asset.id,versionId:version.id,libraryRevision:library.revision,
          mimeType:mime as PlaybackMime,sha256:version.sha256,fileSize:version.fileSize}}/> :
      <div className="asset-placeholder"><Icon name={assetIcon(asset)} size={32}/>
        <span>{status==='missing' || status==='hash_mismatch' ? statusNames[status] : (['audio','video'].includes(asset.assetType)?'本地预览支持 8 MiB、5 分钟以内的 WAV PCM 与 WebM':typeName(asset)+' · 文件信息可在下方查看')}</span></div>}</div>
    <nav className="asset-panel-tabs" aria-label="资产信息">
      <button type="button" aria-pressed={tab==='source'} onClick={()=>setTab('source')}>来源与版本</button>
      <button type="button" aria-pressed={tab==='references'} onClick={()=>setTab('references')}>引用 · {references.length}</button></nav>
    {tab==='source' ? <section className="asset-section" aria-label="来源与版本">
      {versions.length>0 && <label className="asset-version-select">查看版本<select aria-label="查看资产版本" value={version?.id ?? ''} disabled={!ready}
        onChange={e=>selectVersion(e.target.value)}>{versions.map(v=><option key={v.id} value={v.id}>v{v.version}
          {v.current?' · 当前':''} · {v.sourceName}{v.availability==='available'?'':' · '+statusNames[v.availability]}</option>)}</select></label>}
      <dl className="asset-meta"><div><dt>源文件名</dt><dd>{source}</dd></div>
        <div><dt>文件类型</dt><dd>{mime}</dd></div><div><dt>大小</dt><dd>{sizeLabel(version?.fileSize ?? asset.fileSize)}</dd></div>
        {version?.width && version.height ? <div><dt>尺寸</dt><dd>{version.width} × {version.height} 像素</dd></div>:null}
        <div><dt>导入时间</dt><dd>{importDate(version?.createdAt ?? asset.createdAt)}</dd></div>
        <div><dt>文件状态</dt><dd className="asset-status" data-warning={status!=='available'}>{statusNames[status]}</dd></div>
        <div><dt>SHA-256</dt><dd><code>{version?.sha256 ?? asset.sha256}</code></dd></div></dl>
      <div className="asset-actions">
        {version?.availability==='missing' && <button type="button" className="ev-text-action" disabled={!ready}
          onClick={()=>restoreVersion(version.id)}><Icon name="refresh" size={14}/>选择原件恢复</button>}
        {asset.assetType==='attachment' && version && <button type="button" className="ev-text-action"
          disabled={!ready || !available} onClick={copyAttachment}><Icon name="download" size={14}/>另存附件副本</button>}
        <button type="button" className="ev-text-action" disabled={!ready} onClick={()=>edit({kind:'verifyAsset',id:asset.id,versionId:version?.id ?? null})}>
          <Icon name="checkCircle" size={14}/>核验文件</button>
        <button type="button" className="ev-text-action" disabled={!ready} onClick={addVersion}><Icon name="plus" size={14}/>导入新版本</button></div>
    </section>:<section className="asset-section" aria-label="资产引用">
      <div className="ev-heading"><h3>使用位置</h3><button type="button" className="ev-text-action" disabled={!ready || !library.targets.length}
        onClick={newReference}><Icon name="link" size={14}/>添加引用</button></div>
      {references.length ? references.map(reference=>{
        const target=library.targets.find(t=>t.targetType===reference.targetType && t.id===reference.targetId)
        const title=reference.targetTitle??target?.title??('目标不可用 · '+reference.targetId.slice(-8))
        const pin=reference.versionId?versions.find(v=>v.id===reference.versionId):undefined
        return <div className="asset-ref-row" key={reference.id}><div><strong>{title}</strong>
          <small>{targetNames[reference.targetType]} · {reference.usageRole}</small>
          {pin&&<button type="button" className="ev-text-action" disabled={!ready} onClick={()=>selectVersion(pin.id)}>查看固定版本 v{pin.version}</button>}
          {reference.currentRevision!=null&&reference.targetRevision!==reference.currentRevision&&<small>目标已更新至修订 {reference.currentRevision}</small>}</div>
          <button type="button" disabled={!ready} aria-label={'解除引用 · '+title}
            onClick={()=>edit({kind:'removeReference',id:reference.id})}><Icon name="minus" size={14}/></button></div>
      }):<p className="ev-hint">这项素材还没有引用。</p>}
    </section>}
  </aside>
}
