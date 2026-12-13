import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { copyAssetAttachment, pickAssetFile, selectAssetRecovery, readAssetLibrary, releaseAssetFile, type AssetLibrary, type AssetWorkspaceProps } from './api'
import { AssetRecovery } from './AssetRecovery'
import { AssetEditor, imported, type AssetEdit } from './AssetEditor'
import { AssetImage } from './AssetImage'
import { AssetInspector } from './AssetInspector'
import { assetIcon, sizeLabel, statusNames, typeName, typeNames } from './display'
import { imageFormats } from './preview'
import '../events/events.css'
import './assets.css'

type Props=AssetWorkspaceProps & {initialSearch?:{data:AssetLibrary;assetId:string;versionId:string}}
export function AssetWorkspace(props:Props) {
  return <Workspace key={JSON.stringify([props.projectId,props.documentId,props.workId])} {...props}/>
}
function Workspace({projectId,documentId,workId,onDirtyChange,onClose,initialSearch}:Props) {
  const [origin]=useState(initialSearch)
  const [library,setLibrary] = useState<AssetLibrary|null>(origin?.data??null)
  const [attempt,setAttempt] = useState(0)
  const [loading,setLoading] = useState(!origin)
  const [readError,setReadError] = useState(false)
  const [pickerError,setPickerError] = useState('')
  const [recovery,setRecovery] = useState(false)
  const [picking,setPicking] = useState(false)
  const [copying,setCopying] = useState(false)
  const [selectedId,setAsset] = useState(origin?.assetId??'')
  const [versionId,setVersion] = useState(origin?.versionId??'')
  const [query,setQuery] = useState('')
  const [type,setType] = useState('')
  const [filter,setFilter] = useState('')
  const [notice,setNotice] = useState('')
  const [editor,setEditor] = useState<AssetEdit|null>(null)
  const mounted = useRef(false)
  const pickerLock = useRef(false)
  const heldTokens = useRef(new Set<string>())
  const notify = useRef(onDirtyChange)
  notify.current = onDirtyChange
  function release(token:string) {
    if (heldTokens.current.delete(token)) void releaseAssetFile(token).catch(()=>{})
  }
  useLayoutEffect(() => {
    mounted.current=true
    return () => {
      mounted.current=false
      for (const token of heldTokens.current) release(token)
      notify.current?.(false)
    }
  }, [])
  useEffect(() => {
    if(origin&&attempt===0)return
    let live=true
    setLoading(true);setReadError(false)
    readAssetLibrary(projectId).then(value=>{if(live)setLibrary(value)})
      .catch(()=>{if(live)setReadError(true)}).finally(()=>{if(live)setLoading(false)})
    return ()=>{live=false}
  }, [attempt,projectId,origin])
  const matches = useMemo(()=>{
    if (!library) return []
    const used = new Set(library.references.map(r=>r.assetId))
    const inWork = new Set(library.references.filter(r=>(r.targetType==='work' && r.targetId===workId) ||
      (r.targetType==='document' && r.targetId===documentId)).map(r=>r.assetId))
    const needsCheck = new Set(library.versions.filter(v=>v.availability!=='available').map(v=>v.assetId))
    const search=query.trim().toLocaleLowerCase()
    return library.assets.filter(asset=>(!type || typeName(asset)===typeNames[type]) &&
      (!search || [asset.title,asset.fileName,asset.description].some(s=>s.toLocaleLowerCase().includes(search))) &&
      (!filter || (filter==='work' ? inWork.has(asset.id) : filter==='unused' ? !used.has(asset.id) : needsCheck.has(asset.id))))
  },[library,query,type,filter,workId,documentId])
  const currentVersions = useMemo(() => new Map(library?.versions.filter(v=>v.current).map(v=>[v.assetId,v])), [library])
  const selected = matches.find(a=>a.id===selectedId) ?? (origin&&selectedId===origin.assetId?undefined:matches[0])
  const version = library?.versions.find(v=>v.assetId===selected?.id && v.id===versionId) ??
    (origin&&versionId===origin.versionId?undefined:library?.versions.find(v=>v.assetId===selected?.id && v.current))
  const ready=!!library && !readError && !loading && !picking && !copying
  async function chooseFile(destination:{kind:'import';assetId:string|null;key?:string} |
    {kind:'restoreFile';assetId:string;versionId:string}) {
    if (!ready || pickerLock.current || editor) return
    pickerLock.current=true
    setPicking(true);setPickerError('');setNotice('');notify.current?.(true)
    let retained=false
    const key=destination.kind==='import' ? destination.key : undefined
    try {
      const choice = key ? await selectAssetRecovery(projectId,key) : await pickAssetFile(projectId)
      if (!choice) return
      heldTokens.current.add(choice.token)
      if (!mounted.current) { release(choice.token);return }
      retained=true
      setEditor({...destination,choice})
    } catch {
      if (mounted.current) setPickerError(key?'该项目副本已变化、已登记或无法核验。请重新扫描。':'无法选择文件。请重新打开文件选择器。')
    } finally {
      pickerLock.current=false
      if (mounted.current) {
        setPicking(false)
        if (!retained) notify.current?.(false)
      }
    }
  }
  async function copyAttachment() {
    if (!ready || !library || !selected || !version || pickerLock.current || editor) return
    pickerLock.current=true
    setCopying(true);setPickerError('');setNotice('');notify.current?.(true)
    const request={projectId,assetId:selected.id,versionId:version.id,libraryRevision:library.revision}
    try {
      const receipt=await copyAssetAttachment(request)
      if (!receipt || !mounted.current) return
      if (receipt.assetId!==selected.id || receipt.versionId!==version.id || receipt.sha256!==version.sha256) {
        throw new Error('ASSET_FILE_CHANGED')
      }
      setNotice('已另存附件副本 · '+receipt.fileName)
    } catch (cause) {
      if (!mounted.current) return
      const code=cause instanceof Error?cause.message:String(cause)
      setPickerError(code==='ASSET_COPY_EXISTS'?'该文件夹已有同名文件，请选择其他位置。':
        code==='REVISION_CONFLICT' || code==='ASSET_FILE_CHANGED' || code==='ASSET_FILE_MISSING'
          ? '附件版本或文件已变化，请刷新资产库后重试。'
          : '无法确认附件副本。请检查所选文件夹及项目文件状态。')
    } finally {
      pickerLock.current=false
      if (mounted.current) { setCopying(false);notify.current?.(false) }
    }
  }
  function dismiss() {
    if (editor?.kind==='import' || editor?.kind==='restoreFile') release(editor.choice.token)
    setEditor(null)
  }
  function select(id:string) { setAsset(id);setVersion('');setNotice('') }
  function clearFilters() { setQuery('');setType('');setFilter('') }
  function saved(snapshot:AssetLibrary,action:AssetEdit) {
    setLibrary(snapshot)
    if (action.kind==='import' && imported(snapshot)) {
      clearFilters()
      setAsset(snapshot.selectedAssetId);setVersion(snapshot.selectedVersionId)
      const reused = library?.versions.some(v=>v.id===snapshot.selectedVersionId)
      setNotice(reused?'已复用项目中的文件版本':'已导入项目')
    } else if (action.kind==='restoreFile') {
      clearFilters()
      setAsset(action.assetId);setVersion(action.versionId)
      const restored=snapshot.versions.find(v=>v.assetId===action.assetId && v.id===action.versionId)
      setNotice(restored?.availability==='available' ? '已恢复固定版本 v'+restored.version :
        '恢复记录已确认。请核验该版本的当前文件状态。')
    } else if (action.kind==='verifyAsset') {
      const checked = snapshot.versions.find(v=>v.assetId===action.id && (action.versionId ? v.id===action.versionId : v.current))
      const status = checked?.availability ?? snapshot.assets.find(a=>a.id===action.id)?.availability
      setNotice(status?'核验结果 · '+statusNames[status]:'核验已完成')
    } else {
      if(action.kind==='updateAsset')setQuery('')
      setNotice(action.kind==='removeReference'?'已解除引用':'已保存到项目')
    }
    dismiss()
  }

  return <section className="ev-shell asset-shell" aria-label="视觉资产库">
    <header className="ev-top"><span className="ev-app-icon"><Icon name="image" size={20}/></span><h2>视觉资产</h2>
      <span className="ev-top-meta">{library && library.assets.length+' 项资产'}</span><span className="ev-grow"/>
      <span className="ev-status asset-status" data-warning={notice.includes('文件缺失') || notice.includes('内容不匹配')} role="status">{loading?'正在读取…':picking?'正在选择文件…':copying?'正在另存附件…':notice}</span>
      <button type="button" className="ev-icon-btn" disabled={loading || picking || copying || !!editor} aria-label="刷新资产库"
        onClick={()=>{setPickerError('');setAttempt(n=>n+1)}}><Icon name="refresh"/></button>
      <button type="button" disabled={picking || copying} className="ev-icon-btn" aria-label="关闭视觉资产" onClick={onClose}><Icon name="close"/></button></header>
    {readError && <div className="ev-load-error" role="alert">无法读取项目资产库。{library && '当前显示上次读取的内容。'}
      <button type="button" onClick={()=>setAttempt(n=>n+1)}>重试读取</button></div>}
    {pickerError && <p className="ev-load-error" role="alert">{pickerError}</p>}
    {library && <div className="asset-body"><section className="asset-album" aria-label="项目相册">
      <div className="ev-heading"><h3><Icon name="grid"/>项目相册</h3><button type="button" disabled={!ready} onClick={()=>setRecovery(true)}>找回未登记素材</button><button type="button" className="ev-primary"
        disabled={!ready} onClick={()=>void chooseFile({kind:'import',assetId:null})}><Icon name="plus" size={14}/>导入素材</button></div>
      <div className="asset-filterbar"><label className="ev-search"><Icon name="search" size={14}/>
        <input aria-label="搜索资产" placeholder="搜索标题、文件名或说明" value={query} onChange={e=>setQuery(e.target.value)}/></label>
        <select aria-label="按资产类型筛选" value={type} onChange={e=>setType(e.target.value)}><option value="">所有类型</option>
          {Object.entries(typeNames).map(([key,label])=><option key={key} value={key}>{label}</option>)}</select>
        <select aria-label="按使用情况筛选" value={filter} onChange={e=>setFilter(e.target.value)}><option value="">全部资产</option>
          <option value="work">当前作品及文档引用</option><option value="unused">尚无引用</option><option value="check">需核对文件</option></select></div>
      {matches.length ? <>
        <div className="asset-grid">{matches.map(asset=>{
          const current=currentVersions.get(asset.id)
          const preview=imageFormats.includes(asset.mimeType) && (asset.availability==='available' || asset.availability==='unverified')
          return <button type="button" className="asset-card" key={asset.id} aria-label={'选择资产 · '+asset.title+' · '+asset.sha256.slice(0,8)}
            aria-pressed={asset.id===selected?.id} disabled={copying} onClick={()=>select(asset.id)}>
            <span className="asset-card-media">{preview?<AssetImage thumbnail projectId={projectId} assetId={asset.id} versionId={current?.id}
              refreshKey={asset.sha256} alt=""/>:<Icon name={assetIcon(asset)} size={24}/>}</span>
            <span className="asset-card-info"><strong>{asset.title}</strong><small className="asset-status" data-warning={asset.availability!=='available'}>
              {typeName(asset)} · {asset.availability==='available'?sizeLabel(asset.fileSize):statusNames[asset.availability]} · v{asset.version}</small></span>
          </button>})}</div>
        <select className="asset-mobile-pick" aria-label="选择资产" value={selected?.id} disabled={copying} onChange={e=>select(e.target.value)}>
          {matches.map(a=><option value={a.id} key={a.id}>{a.title} · v{a.version} · {a.sha256.slice(0,8)}</option>)}</select>
      </>:<div className="asset-empty"><Icon name={library.assets.length?'search':'image'} size={28}/>
        <h3>{library.assets.length?'没有匹配的资产':'项目相册为空'}</h3>
        {library.assets.length?<button type="button" onClick={clearFilters}>清除筛选</button>:<p>导入本机图片、视频、音频或附件后，即可查看来源并关联作品。</p>}</div>}
    </section>{selected && <AssetInspector key={selected.id} projectId={projectId} library={library} asset={selected} version={version}
      selectVersion={setVersion} workId={workId} ready={ready} addVersion={()=>void chooseFile({kind:'import',assetId:selected.id})}
      restoreVersion={id=>void chooseFile({kind:'restoreFile',assetId:selected.id,versionId:id})}
      copyAttachment={()=>void copyAttachment()}
      edit={action=>{if(ready){setNotice('');setEditor(action)}}}/>}</div>}
    {recovery && <AssetRecovery projectId={projectId} close={()=>setRecovery(false)}
      choose={key=>{setRecovery(false);void chooseFile({kind:'import',assetId:null,key})}}/>}
    {editor && library && <AssetEditor initial={editor} chosenVersion={version?.id} library={library} projectId={projectId} documentId={documentId} workId={workId}
      onDirtyChange={onDirtyChange} dismiss={dismiss} saved={saved} refresh={setLibrary}/>}
  </section>
}
