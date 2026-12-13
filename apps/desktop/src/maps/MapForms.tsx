import { useEffect, useRef, useState, type FormEvent } from 'react'
import { importAsset, pickAssetFile, releaseAssetFile, type AssetImportRequest, type AssetLibrary } from '../assets/api'
import { imageFormats } from '../assets/preview'
import { Icon } from '../Icons'
import { mapFailure, geometryNames, type Choice, type ImageKey, type Layer, type MapFields, type MarkFields, type Vertex } from './api'

interface Images {
  projectId: string
  documentId: string
  library: AssetLibrary
  onLibrary: (library: AssetLibrary)=>void
  onImage: (key:ImageKey)=>void
  image?:ImageKey
  disabled?:boolean
}

export function ImagePicker({projectId,documentId,library,onLibrary,onImage,image,disabled}:Images) {
  const [busy, setBusy]=useState(false)
  const [failure,setFailure]=useState('')
  const pending=useRef<AssetImportRequest | undefined>(undefined)
  const running=useRef(false)
  const mounted=useRef(true)
  useEffect(()=>{
    mounted.current=true
    return ()=>{
      mounted.current=false
      const request=pending.current
      if (request && !running.current) void releaseAssetFile(request.token).catch(()=>{})
    }
  },[])
  const choices=library.versions.filter(version=>version.availability==='available' && imageFormats.includes(version.mimeType))
  async function choose() {
    if (running.current || disabled) return
    running.current=true
    setBusy(true)
    setFailure('')
    try {
      let request=pending.current
      if (!request) {
        const choice=await pickAssetFile(projectId)
        if (!choice) return
        if (!mounted.current) {
          await releaseAssetFile(choice.token)
          return
        }
        request={projectId,documentId,commandId:crypto.randomUUID(),expectedRevision:library.revision,token:choice.token,assetId:null}
        pending.current=request
      }
      const next=await importAsset(request)
      pending.current=undefined
      if (!mounted.current) return
      onLibrary(next)
      const found=next.versions.find(v=>v.id===next.selectedVersionId && v.assetId===next.selectedAssetId)
      if (found && imageFormats.includes(found.mimeType) && found.availability==='available')
        onImage({assetId:found.assetId,assetVersionId:found.id})
      else setFailure('已导入资产。地图只能使用可预览的 PNG、JPEG、GIF 或 WebP 图片。')
    } catch (error) {
      const reason=error instanceof Error ? error.message : String(error)
      if (reason!=='MIGRATION_COMMIT_UNKNOWN' && pending.current) {
        const request=pending.current
        pending.current=undefined
        await releaseAssetFile(request.token).catch(()=>{})
      }
      if (mounted.current) setFailure(mapFailure(error))
    } finally {
      running.current=false
      if (mounted.current) setBusy(false)
      else if (pending.current) void releaseAssetFile(pending.current.token).catch(()=>{})
    }
  }
  return <div className="map-image-picker">
    <label>固定图片版本
      <select aria-label="固定图片版本" value={image?.assetVersionId??''} disabled={disabled||busy}
        onChange={e=>{
          const selected=choices.find(v=>v.id===e.currentTarget.value)
          if (selected) onImage({assetId:selected.assetId,assetVersionId:selected.id})
        }}>
        <option value="" disabled>{choices.length?'从项目选择图片…':'项目中没有可用图片'}</option>
        {choices.map(v=><option key={v.id} value={v.id}>
          {library.assets.find(a=>a.id===v.assetId)?.title||v.sourceName} · 版本 {v.version}
        </option>)}
      </select>
    </label>
    <button type="button" onClick={()=>void choose()} disabled={disabled||busy||!documentId}>
      <Icon name="folderOpen" size={15}/>{busy?'正在导入…':pending.current?'重试导入':'导入图片'}
    </button>
    {failure && <p role="alert">{failure}</p>}
  </div>
}

function LorePicker({lore,worlds,value,onChange,disabled}:{lore:Choice[];worlds:Choice[];value:string|null;
  onChange:(id:string|null)=>void;disabled?:boolean}) {
  return <label>设定引用<select aria-label="设定引用" value={value??''} disabled={disabled} onChange={e=>onChange(e.target.value||null)}>
    <option value="">不关联设定</option>
    {lore.map(row=><option key={row.id} value={row.id} disabled={row.archived}>
      {row.name} · {worlds.find(w=>w.id===row.worldId)?.name||'项目通用'}{row.archived?' · 已归档':''}
    </option>)}
  </select></label>
}

export function MetadataFields({worlds,lore,value,onChange,disabled}:{worlds:Choice[];lore:Choice[];value:MapFields;
  onChange:(value:MapFields)=>void;disabled:boolean}) {
  return <fieldset disabled={disabled} className="map-metadata">
    <label>地图名称<input aria-label="地图名称" value={value.name} autoFocus maxLength={200}
      onChange={e=>onChange({...value,name:e.target.value})}/></label>
    <label>所属世界<select aria-label="地图所属世界" value={value.worldId??''}
      onChange={e=>onChange({...value,worldId:e.target.value||null})}>
      <option value="">项目通用</option>
      {worlds.map(world=><option key={world.id} value={world.id} disabled={world.archived}>{world.name}</option>)}
    </select></label>
    <LorePicker lore={lore} worlds={worlds} value={value.loreEntityId} onChange={id=>onChange({...value,loreEntityId:id})}/>
    <label>地图说明<textarea aria-label="地图说明" rows={3} value={value.description}
      onChange={e=>onChange({...value,description:e.target.value})}/></label>
  </fieldset>
}

export type CoordinateInput=[string,string]
interface CoordinateProps {
  input:CoordinateInput
  onInput:(value:CoordinateInput)=>void
}
function Coordinates({kind,points,onChange,disabled,input,onInput,canDiscard}:CoordinateProps&{
  kind:MarkFields['geometryKind'];points:Vertex[];onChange:(points:Vertex[])=>void;disabled:boolean;canDiscard:boolean
}) {
  const [x,y]=input
  const pending=x!==''||y!==''
  const valid=input.every(text=>/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/u.test(text)&&Number(text)>=0&&Number(text)<=1)
  return <>
    {!!points.length && <ol className="map-coordinates" aria-label="归一化坐标">
      {points.map(([a,b],i)=><li key={i}><span>{i+1} · {a.toFixed(4)}, {b.toFixed(4)}</span>
        <button type="button" aria-label={'移除坐标 '+(i+1)} disabled={disabled||pending} onClick={()=>onChange(points.filter((_,j)=>i!==j))}>
          <Icon name="close" size={14}/>
        </button>
      </li>)}
    </ol>}
    <div className="map-coordinate-input">
      <label>X<input aria-label="坐标 X" inputMode="decimal" value={x} onChange={e=>onInput([e.target.value,y])} disabled={disabled}/></label>
      <label>Y<input aria-label="坐标 Y" inputMode="decimal" value={y} onChange={e=>onInput([x,e.target.value])} disabled={disabled}/></label>
      <button type="button" disabled={!valid||disabled||points.length>=512} onClick={()=>{
        const point:Vertex=[Number(x),Number(y)]
        onChange(kind==='point'?[point]:[...points,point]);onInput(['',''])
      }}>{kind==='point'?'设定坐标':'添加坐标'}</button>
      {pending&&<button type="button" disabled={!canDiscard} onClick={()=>onInput(['',''])}>放弃未应用坐标</button>}
    </div>
    {pending&&<p role="status">{valid?'请应用或放弃本次坐标后保存标注。':'请输入两个 0 至 1 的坐标，或放弃本次坐标。'}</p>}
  </>
}

interface MarkerProps extends CoordinateProps {
  layers:Layer[]; lore:Choice[]; worlds:Choice[]; fields:MarkFields
  disabled:boolean; canCancel:boolean; onChange:(fields:MarkFields)=>void; onSave:()=>void; onCancel:()=>void
}
export function MarkerForm({layers,lore,worlds,fields,disabled,canCancel,input,onInput,onChange,onSave,onCancel}:MarkerProps) {
  const composing=useRef(false)
  const count=fields.geometryKind==='point'?1:fields.geometryKind==='line'?2:3
  const pending=input.some(value=>value!=='')
  const canSave=!disabled && !pending && !!fields.name.trim() && !!fields.layerId && fields.vertices.length>=count
  function submit(event:FormEvent) {
    event.preventDefault()
    if (canSave && !composing.current) onSave()
  }
  return <form className="map-marker-form" aria-label="编辑标注" onSubmit={submit}
    onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}
    onKeyDown={e=>{
      if (!e.ctrlKey || e.code!=='KeyS') return
      e.stopPropagation();e.preventDefault()
      if (!e.repeat && canSave && !e.nativeEvent.isComposing && !composing.current) e.currentTarget.requestSubmit()
    }}>
    <h2>{geometryNames[fields.geometryKind]}标注</h2>
    <p>在地图上点选，或输入 0 至 1 的坐标。</p>
    <label>标注名称<input aria-label="标注名称" maxLength={200} value={fields.name}
      onChange={e=>onChange({...fields,name:e.target.value})} disabled={disabled}/></label>
    <label>所属图层<select aria-label="标注图层" value={fields.layerId}
      onChange={e=>onChange({...fields,layerId:e.target.value})} disabled={disabled}>
      {layers.map(layer=><option key={layer.id} value={layer.id}>{layer.name}{layer.visible?'':' · 已隐藏'}</option>)}
    </select></label>
    <LorePicker worlds={worlds} lore={lore} value={fields.loreEntityId} disabled={disabled} onChange={id=>onChange({...fields,loreEntityId:id})}/>
    <label>标注说明<textarea aria-label="标注说明" rows={2} value={fields.note}
      onChange={e=>onChange({...fields,note:e.target.value})} disabled={disabled}/></label>
    <Coordinates input={input} onInput={onInput} canDiscard={canCancel} kind={fields.geometryKind} points={fields.vertices} disabled={disabled}
      onChange={vertices=>onChange({...fields,vertices})}/>
    <div className="map-form-actions">
      <button type="button" disabled={!canCancel||pending} onClick={onCancel}>取消编辑</button>
      <button type="submit" className="map-primary" disabled={!canSave}>保存标注</button>
    </div>
  </form>
}
