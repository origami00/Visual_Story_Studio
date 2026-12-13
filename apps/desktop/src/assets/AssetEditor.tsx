import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { importAsset, mutateAssetLibrary, readAssetLibrary, type AssetAction, type AssetFileChoice, type AssetImportRequest,
  type AssetLibrary, type AssetMutation, type AssetWorkspaceProps, type ImportedAssets } from './api'
import { sizeLabel, statusNames, targetNames } from './display'

export type AssetEdit = AssetAction | {kind:'import'; choice:AssetFileChoice; assetId:string|null}
type Job = {method:'import';request:AssetImportRequest} | {method:'mutate';request:AssetMutation}
interface Props extends Omit<AssetWorkspaceProps,'onClose'> {
  initial:AssetEdit
  library:AssetLibrary
  dismiss:()=>void
  saved:(library:AssetLibrary, action:AssetEdit)=>void
  refresh:(library:AssetLibrary)=>void
}
const titles = {
  import:'导入素材', updateAsset:'编辑资产资料', addReference:'添加引用', removeReference:'解除引用', verifyAsset:'核验文件',
}
const messages:Record<string,string> = {
  COMMAND_INVALID:'项目未接受这项操作，请核对输入。',
  TARGET_NOT_FOUND:'资产、版本或引用目标已失效。请核对项目。',
  COMMAND_PERMISSION_DENIED:'项目拒绝写入。请检查目录权限。',
  PROJECT_BUSY:'项目正忙，请稍后重试。',
  MIGRATION_SQL_FAILED:'项目写入失败。请检查目录权限和磁盘空间。',
  ASSET_SELECTION_INVALID:'文件选择已失效。请重新选择。',
  ASSET_TOKEN_INVALID:'文件选择已失效。请重新选择。',
  ASSET_SCOPE_INVALID:'该目标或版本不属于当前项目。',
  ASSET_DUPLICATE:'项目中已经存在相同的引用。',
  ASSET_IO:'无法读取或写入文件。请核对文件与项目目录。',
  IDEMPOTENCY_KEY_REUSED:'保存标识发生冲突，请保留输入并核对项目。',
}
export function AssetEditor({initial,library,projectId,documentId,workId,dismiss,saved,refresh,onDirtyChange}:Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const [draft,setDraft] = useState(initial)
  const revision = useRef(library.revision)
  const lastJob = useRef<Job|null>(null)
  const lock = useRef(false)
  const [busy,setBusy] = useState(false)
  const [discard,askDiscard] = useState(false)
  const [outcome,setOutcome] = useState<'editing'|'unknown'|'conflict'>('editing')
  const [remote,setRemote] = useState<AssetLibrary|null>(null)
  const [error,setError] = useState('')
  const changed = JSON.stringify(initial)!==JSON.stringify(draft)
  const guarded = changed || busy || outcome!=='editing' || draft.kind==='import'
  const notify = useRef(onDirtyChange)
  notify.current = onDirtyChange
  useLayoutEffect(() => {
    const modal = dialog.current!
    modal.showModal()
    return () => { modal.close();notify.current?.(false) }
  }, [])
  useLayoutEffect(() => {
    notify.current?.(guarded)
    if (!guarded) return
    const guard = (e: BeforeUnloadEvent) => { e.preventDefault();e.returnValue='' }
    window.addEventListener('beforeunload',guard)
    return () => window.removeEventListener('beforeunload',guard)
  }, [guarded])

  function close() {
    if (lock.current) return
    if (discard) askDiscard(false)
    else if (changed || outcome!=='editing') askDiscard(true)
    else dismiss()
  }
  function makeJob():Job {
    const context = {projectId,documentId,expectedRevision:revision.current,commandId:crypto.randomUUID()}
    return draft.kind==='import' ?
      {method:'import',request:{...context,token:draft.choice.token,assetId:draft.assetId}} :
      {method:'mutate',request:{...context,action:draft}}
  }
  async function submit(retry=false) {
    if (lock.current) return
    if (draft.kind==='updateAsset' && !draft.title.trim()) { setError('请填写资产标题。');return }
    if (draft.kind==='addReference' && (!draft.reference.targetId || !draft.reference.usageRole.trim())) {
      setError('请选择引用目标并填写用途。');return
    }
    const job = retry && lastJob.current ? lastJob.current : makeJob()
    lastJob.current=job;lock.current=true;notify.current?.(true);setBusy(true);setError('')
    try {
      const snapshot = job.method==='import' ? await importAsset(job.request) : await mutateAssetLibrary(job.request)
      saved(snapshot,draft)
    } catch (failure) {
      const code = failure instanceof Error ? failure.message : String(failure)
      if (code==='REVISION_CONFLICT') {
        setOutcome('conflict');setError('资产库已经更新。请先对照最新记录。')
      } else if (code==='MIGRATION_SQL_FAILED' && job.method==='import') {
        setOutcome('unknown');setError('资产登记失败。请检查磁盘后用原命令重试；重新打开项目后，可在相册找回未登记素材。')
      } else if (Object.hasOwn(messages,code) || (code.startsWith('ASSET_') && !code.includes('COMMIT_UNKNOWN'))) {
        setOutcome('editing');setError(messages[code] ?? '资产服务未接受这项操作。请核对文件、版本和引用后重试。')
      } else {
        setOutcome('unknown');setError('暂时无法确认提交结果。核对时将重用原命令。')
      }
    } finally { lock.current=false;setBusy(false) }
  }
  const verifyStarted = useRef(false)
  useEffect(() => {
    if (initial.kind==='verifyAsset' && !verifyStarted.current) {
      verifyStarted.current=true;void submit()
    }
  }, [])
  async function compare() {
    if (lock.current) return
    lock.current=true;setBusy(true)
    try { setRemote(await readAssetLibrary(projectId));setError('') }
    catch { setError('无法读取磁盘版本。请保留输入后重试。') }
    finally { lock.current=false;setBusy(false) }
  }
  function adopt() {
    if (!remote) return
    revision.current=remote.revision;lastJob.current=null;refresh(remote);setRemote(null);setOutcome('editing')
  }

  const reference = draft.kind==='removeReference' ? library.references.find(r=>r.id===draft.id) : null
  const target = reference && library.targets.find(t=>t.targetType===reference.targetType && t.id===reference.targetId)
  const assetId = draft.kind==='import' ? draft.assetId : draft.kind==='addReference' ? draft.reference.assetId :
    draft.kind==='removeReference' ? reference?.assetId : draft.id
  const currentAsset = assetId ? library.assets.find(a=>a.id===assetId) : null
  const remoteAsset = remote?.assets.find(a=>a.id===assetId)
  const version = draft.kind==='verifyAsset' ? library.versions.find(v=>v.assetId===draft.id && (draft.versionId ? v.id===draft.versionId : v.current)) : null
  return <dialog className="ev-dialog asset-dialog" aria-label={titles[draft.kind]} ref={dialog}
    onCancel={e=>{e.preventDefault();e.stopPropagation();close()}} onKeyDown={e=>{
      e.stopPropagation()
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase()==='s') {
        e.preventDefault()
        if (!busy && !discard && !e.nativeEvent.isComposing && outcome==='editing' && draft.kind!=='removeReference') void submit()
      }
    }}>
    <div className="ev-dialog-head"><h2>{titles[draft.kind]}</h2><button type="button" aria-label="关闭编辑" disabled={busy} onClick={close}><Icon name="close"/></button></div>
    {discard ? <div className="ev-confirm"><h3>放弃当前操作？</h3>
      <p>{outcome==='unknown'?'上一次提交的结果仍待核对。关闭后可刷新资产库查看。':'未提交的输入将丢失。'}</p>
      <div className="ev-actions"><button autoFocus type="button" onClick={()=>askDiscard(false)}>继续编辑</button>
        <button type="button" className="ev-danger" onClick={dismiss}>放弃更改</button></div></div>:
      <form onSubmit={e=>{e.preventDefault();if(outcome==='editing')void submit()}}>
        <fieldset disabled={busy || outcome==='unknown'}>
          {draft.kind==='import' && <>
            <div className="asset-pick-info"><Icon name="file" size={24}/><div><strong>{draft.choice.name}</strong><small>{sizeLabel(draft.choice.size)}</small></div></div>
            <label>导入到<select aria-label="导入到" value={draft.assetId ?? ''} onChange={e=>setDraft({...draft,assetId:e.target.value || null})}>
              <option value="">独立资产</option>{library.assets.map(a=><option key={a.id} value={a.id}>{a.title} · v{a.version} · {a.sha256.slice(0,8)}</option>)}</select></label>
            <p className="asset-hint">{draft.assetId?'作为该资产的新文件版本导入。既有版本可继续查阅。':'项目会核对内容指纹，相同文件可复用已有资产。'}</p>
            {library.assets.some(a=>a.fileName.toLocaleLowerCase()===draft.choice.name.toLocaleLowerCase()) && <p className="asset-warning">
              库中已有同名文件。不同内容可作为独立资产，也可选定旧资产追加版本。</p>}
          </>}
          {draft.kind==='updateAsset' && <>
            <label>资产标题<input aria-label="资产标题" value={draft.title} onChange={e=>setDraft({...draft,title:e.target.value})}/></label>
            <label>资料说明<textarea aria-label="资料说明" rows={4} value={draft.description} onChange={e=>setDraft({...draft,description:e.target.value})}/></label>
          </>}
          {draft.kind==='addReference' && <>
            <label>引用类型<select aria-label="引用类型" value={draft.reference.targetType} onChange={e=>{
              const targetType = e.target.value as 'document'|'work'
              const preferred = targetType==='work' ? workId : documentId
              const choices=library.targets.filter(t=>t.targetType===targetType)
              const targetId=choices.find(t=>t.id===preferred)?.id ?? choices[0]?.id ?? ''
              setDraft({...draft,reference:{...draft.reference,targetType,targetId}})
            }}>{Object.entries(targetNames).map(([key,label])=><option value={key} key={key}>{label}</option>)}</select></label>
            <label>引用目标<select aria-label="引用目标" value={draft.reference.targetId}
              onChange={e=>setDraft({...draft,reference:{...draft.reference,targetId:e.target.value}})}>
              {library.targets.filter(t=>t.targetType===draft.reference.targetType).map(t=><option value={t.id} key={t.id}>{t.title}</option>)}</select></label>
            <label>引用用途<input aria-label="引用用途" value={draft.reference.usageRole}
              onChange={e=>setDraft({...draft,reference:{...draft.reference,usageRole:e.target.value}})}/></label>
          </>}
          {draft.kind==='removeReference' && <p>解除「{target?.title ?? '引用目标'}」对「{currentAsset?.title}」的引用。项目中的文件及版本将保留。</p>}
          {draft.kind==='verifyAsset' && <p>核验「{currentAsset?.title}」{version && ' v'+version.version} 的项目文件与 SHA-256。</p>}
        </fieldset>
        {error && <p className="ev-error" role="alert">{error}</p>}
        {remote && <div className="ev-comparison"><h3>磁盘版本 · {remote.revision}</h3>
          <p>{remoteAsset ? remoteAsset.title+' · v'+remoteAsset.version+' · '+statusNames[remoteAsset.availability] :
            '库中有 '+remote.assets.length+' 项资产、'+remote.references.length+' 项引用。'}</p>
          {remoteAsset?.description && <pre>{remoteAsset.description}</pre>}
          <p>采用这次读取的版本后，可检查上方输入再提交。</p></div>}
        <div className="ev-actions"><button type="button" disabled={busy} onClick={close}>取消</button>
          {outcome==='conflict' ? <button key="compare" type="button" className="ev-primary" disabled={busy}
            onClick={e=>{e.preventDefault();if(remote)adopt();else void compare()}}>{remote?'以此版本继续编辑':'对照磁盘版本'}</button> :
            outcome==='unknown' ? <button key="retry" type="button" className="ev-primary" disabled={busy}
              onClick={()=>void submit(true)}>核对并重试</button> :
            <button key="submit" type="submit" className="ev-primary" disabled={busy || (draft.kind==='updateAsset' && !changed)}>
              {busy?'正在处理…':draft.kind==='import'?'导入文件':draft.kind==='verifyAsset'?'重新核验':draft.kind==='removeReference'?'确认解除':'保存'}</button>}
        </div>
      </form>}
  </dialog>
}

export function imported(snapshot:AssetLibrary):snapshot is ImportedAssets {
  return 'selectedAssetId' in snapshot && 'selectedVersionId' in snapshot
}
