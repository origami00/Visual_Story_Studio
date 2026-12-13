import { useEffect, useRef, useState } from 'react'
import { Dialog } from '../UI'
import { AssetImage } from '../assets/AssetImage'
import { imageFormats } from '../assets/preview'
import { availabilityName, mutateShots, readShots, type ShotGraph, type ShotRequest, type SourceSelection } from './model'

export interface ShotSourceContext {
  projectId:string;workId:string;documentId:string;shotId:string
}
interface Props {
  context:ShotSourceContext
  onClose:()=>void
  onPending:(active:boolean)=>void
  onSaved:(graph:ShotGraph,shotId:string)=>void
}
const emptySelection:SourceSelection={title:false,visual:false,image:false}

export function ShotSourceReview({context,onClose,onPending,onSaved}:Props) {
  const {projectId,workId,documentId,shotId}=context
  const [graph,setGraph]=useState<ShotGraph>()
  const [selection,select]=useState(emptySelection)
  const [attempt,refresh]=useState(0)
  const [error,setError]=useState('')
  const [loading,setLoading]=useState(true)
  const [busy,setBusy]=useState(false)
  const [outcome,setOutcome]=useState<'editing'|'conflict'|'unknown'>('editing')
  const last=useRef<ShotRequest|null>(null)
  const lock=useRef(false)
  const mounted=useRef(false)
  const shot=graph?.shots.find(item=>item.id===shotId)
  const source=graph?.sources.find(item=>item.boardId===shot?.sourceBoardId && item.itemId===shot?.sourceItemId)
  const sourceImage=source?.versionId && graph?.assets.find(item=>item.assetId===source.assetId && item.versionId===source.versionId)
  const raster=sourceImage && imageFormats.includes(sourceImage.mimeType) ? sourceImage : null
  const bound=shot?.pins.some(pin=>pin.assetId===source?.assetId && pin.versionId===source?.versionId)
  const titleChanged=!!shot && !!source && shot.title!==source.title
  const visualChanged=!!shot && !!source && shot.brief.visual!==source.description
  const visualRequired=!!shot && !!source && shot.productionStatus!=='draft' && !source.description.trim()
  const canAddImage=!!source?.active && raster?.availability==='available' && !bound
  const editable=!busy && outcome==='editing' && !!source?.active
  const hasSelection=selection.title || selection.visual || selection.image

  useEffect(()=>{
    mounted.current=true
    return ()=>{mounted.current=false;onPending(false)}
  },[onPending])
  useEffect(()=>{
    let live=true
    setGraph(undefined);setError('');setLoading(true);setOutcome('editing')
    select(emptySelection);last.current=null
    readShots(projectId,workId).then(result=>{if(live)setGraph(result)})
      .catch(()=>{if(live)setError('无法读取已保存的镜头和分镜，请重试。')})
      .finally(()=>{if(live)setLoading(false)})
    return ()=>{live=false}
  },[projectId,workId,attempt])
  function choose(key:keyof SourceSelection,value:boolean) {
    select(previous=>({...previous,[key]:value}))
  }
  async function submit(retry=false) {
    if(lock.current)return
    const request=retry ? last.current : graph && shot && source?.active && editable && hasSelection ? {
      projectId,workId,documentId,expectedRevision:graph.revision,commandId:crypto.randomUUID(),
      action:{kind:'adoptShotSource' as const,id:shot.id,sourceFingerprint:source.fingerprint,selection},
    } : null
    if(!request)return
    last.current=request;lock.current=true;setBusy(true);setError('');onPending(true)
    let unknown=false
    try {
      const updated=await mutateShots(request)
      if(mounted.current)onSaved(updated,shotId)
    } catch(reason) {
      if(!mounted.current)return
      const code=reason instanceof Error?reason.message:String(reason)
      if(['REVISION_CONFLICT','SHOT_SOURCE_CHANGED','ASSET_FILE_CHANGED','ASSET_FILE_MISSING','ASSET_NOT_AVAILABLE',
        'ASSET_SCOPE_INVALID','ASSET_PREVIEW_UNSUPPORTED'].includes(code)) {
        setOutcome('conflict')
        setError('镜头、来源分镜或原图已变化。读取最新对照后请重新选择。')
      } else if(code==='SHOT_BRIEF_INCOMPLETE') {
        setOutcome('editing');setError('此制作阶段需要保留画面内容和预计时长。')
      } else if(['COMMAND_INVALID','SHOT_SCOPE_INVALID','PROJECT_BUSY','COMMAND_PERMISSION_DENIED','IDEMPOTENCY_KEY_REUSED',
        'SHOT_DATA_INVALID','HISTORY_INVALID','TARGET_NOT_FOUND','MIGRATION_SQL_FAILED'].includes(code)) {
        setOutcome('editing');setError('项目未采用所选内容。可重读对照后再处理。')
      } else {
        unknown=true;setOutcome('unknown');setError('暂时无法确认采用结果。可重试原提交以核对。')
      }
    } finally {
      lock.current=false
      if(mounted.current){setBusy(false);onPending(unknown)}
    }
  }
  return <Dialog title="核对分镜来源" close={onClose} busy={busy} error={error}>
    {loading && <p role="status">正在读取已保存的镜头和分镜…</p>}
    {graph && (!shot || !source) && <p role="status">当前镜头的来源分镜已不可用。</p>}
    {shot && source && <div className="sh-source-review">
      <div className="sh-source-label"><strong>{source.boardTitle} / {source.title}</strong>
        {!source.active && <small>此来源分镜已停用，供核对原关联。</small>}</div>
      <section aria-label="标题对照">
        <h3>标题</h3>
        <Comparison shot={shot.title} source={source.title}/>
        {titleChanged && <label><input type="checkbox" disabled={!editable} checked={selection.title}
          onChange={event=>choose('title',event.target.checked)}/>采用分镜标题</label>}
      </section>
      <section aria-label="画面对照">
        <h3>画面内容</h3>
        <Comparison shot={shot.brief.visual} source={source.description}/>
        {visualChanged && <label><input type="checkbox" disabled={!editable || visualRequired} checked={selection.visual}
          onChange={event=>choose('visual',event.target.checked)}/>采用分镜画面</label>}
        {visualChanged && visualRequired && <small>来源画面为空，此制作阶段需要保留画面内容。</small>}
      </section>
      <section aria-label="固定图片对照">
        <h3>分镜主图</h3>
        {raster?<><p>{raster.title} · v{raster.version} · {availabilityName(raster.availability)}</p>
          {(raster.availability==='available' || raster.availability==='unverified') &&
            <div className="sh-source-image"><AssetImage projectId={projectId} assetId={raster.assetId}
              versionId={raster.versionId} alt={'来源主图 · '+raster.title+' · v'+raster.version}/></div>}</>:
          <p>{source.versionId?'原版本不可用':'来源分镜暂无主图。'}</p>}
        {bound?<p>镜头已绑定此固定版本。</p>:canAddImage && <label><input type="checkbox" disabled={!editable}
          checked={selection.image} onChange={event=>choose('image',event.target.checked)}/>附加此版本为分镜原画</label>}
        {!!shot.pins.length && <ul aria-label="镜头已绑定素材">{shot.pins.map(pin=>{
          const image=graph?.assets.find(item=>item.assetId===pin.assetId && item.versionId===pin.versionId)
          return <li key={pin.versionId+'-'+pin.usageRole}>{image?image.title+' · v'+image.version:'原版本不可用'} · {pin.usageRole}</li>
        })}</ul>}
      </section>
    </div>}
    <div className="actions">
      <button type="button" disabled={busy} onClick={onClose}>返回镜头表</button>
      {outcome!=='unknown' && <button type="button" disabled={loading || busy}
        onClick={()=>refresh(value=>value+1)}>读取最新对照</button>}
      {outcome==='unknown'?<button type="button" className="primary" disabled={busy}
        onClick={()=>void submit(true)}>核对原提交</button>:
        <button type="button" className="primary" disabled={!editable || !hasSelection}
          onClick={()=>void submit()}>确认采用所选内容</button>}
    </div>
  </Dialog>
}

function Comparison({shot,source}:{shot:string;source:string}) {
  return <dl className="sh-source-compare">
    <div><dt>已保存镜头</dt><dd>{shot || '未填写'}</dd></div>
    <div><dt>当前来源分镜</dt><dd>{source || '未填写'}</dd></div>
  </dl>
}
