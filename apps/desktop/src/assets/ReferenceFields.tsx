import type {AssetReference, AssetLibrary} from './api'
import {targetNames} from './display'
import {StoryTargetPicker} from './StoryTargetPicker'

interface Props {
  projectId:string
  documentId:string
  workId:string
  chosenVersion?:string
  library:AssetLibrary
  reference:AssetReference
  onChange:(next:AssetReference)=>void
}

export function ReferenceFields({projectId,documentId,workId,chosenVersion,library,reference,onChange}:Props) {
  const {targetType,targetId,assetId,id,usageRole}=reference
  const versions=library.versions.filter(v=>v.assetId===assetId)
  function choose(kind:AssetReference['targetType']) {
    if(kind==='work'||kind==='document'){
      const preferred=kind==='work'?workId:documentId
      const choices=library.targets.filter(t=>t.targetType===kind)
      const target=choices.find(t=>t.id===preferred)??choices[0]
      onChange({id,assetId,targetType:kind,targetId:target?.id??'',usageRole})
    }else{
      const version=versions.find(v=>v.id===chosenVersion)??versions.find(v=>v.current)
      onChange({id,assetId,targetType:kind,targetId:'',versionId:version?.id,usageRole})
    }
  }
  return <>
    <label>引用类型<select aria-label="引用类型" value={targetType} onChange={e=>choose(e.target.value as AssetReference['targetType'])}>
      {Object.entries(targetNames).map(([key,label])=><option value={key} key={key}>{label}</option>)}</select></label>
    {targetType==='work'||targetType==='document'?
      <label>引用目标<select aria-label="引用目标" value={targetId} onChange={e=>onChange({...reference,targetId:e.target.value})}>
        {library.targets.filter(t=>t.targetType===targetType).map(t=><option value={t.id} key={t.id}>{t.title}</option>)}
      </select></label>:<>
        <label>固定素材版本<select aria-label="固定素材版本" value={reference.versionId??''} onChange={e=>onChange({...reference,versionId:e.target.value})}>
          {versions.map(v=><option key={v.id} value={v.id}>v{v.version} · {v.sourceName} · {v.sha256.slice(0,8)}</option>)}
        </select></label>
        <StoryTargetPicker key={targetType} projectId={projectId} documentId={documentId} kind={targetType}
          targetId={targetId} onSelect={target=>onChange({...reference,targetId:target?.id??'',targetRevision:target?.revision})}/>
        <small>添加素材新版本时，这条引用仍指向所选版本。</small>
      </>}
    <label>引用用途<input aria-label="引用用途" value={usageRole} maxLength={100}
      onChange={e=>onChange({...reference,usageRole:e.target.value})}/></label>
  </>
}
