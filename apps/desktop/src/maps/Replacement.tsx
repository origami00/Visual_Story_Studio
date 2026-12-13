import { useState } from 'react'
import { Icon } from '../Icons'
import type { AssetLibrary } from '../assets/api'
import { ImagePicker } from './MapForms'
import { MapCanvas } from './MapCanvas'
import { mapFailure, mapNative, useMapImage, type Calibration, type ImageKey, type ImageMap, type MapData, type Marker, type Vertex } from './api'

interface Props {
  map: ImageMap
  data: MapData
  markers: Marker[]
  library: AssetLibrary
  documentId: string
  disabled: boolean
  canCancel: boolean
  onLibrary: (library:AssetLibrary)=>void
  onSave: (image: ImageKey, calibration: Calibration)=>void
  onCancel: ()=>void
}

function AnchorFields({ points, label, update, disabled }: {
  points:Vertex[]; label:string; update:(points:Vertex[])=>void; disabled:boolean
}) {
  return <div className="map-anchor-fields" aria-label={label}>
    {[0,1,2].map(i=><div key={i}>
      <span>锚点 {i+1}</span>
      {(['X','Y'] as const).map((axis,j)=><label key={axis}>{axis}
        <input aria-label={label+' '+(i+1)+' '+axis} type="number" min="0" max="1" step="any" disabled={disabled}
          value={points[i]?.[j] ?? ''} onChange={e=>{
            if (e.target.value==='' || i>points.length) return
            const value=e.target.valueAsNumber
            if (!Number.isFinite(value)||value<0||value>1) return
            const prior=points[i]??[0,0]
            const next:Vertex=j===0?[value,prior[1]]:[prior[0],value]
            update(i===points.length?[...points,next]:points.map((point,k)=>i===k?next:point))
          }}/>
      </label>)}
    </div>)}
  </div>
}

export function Replacement({ map,data,markers,library,documentId,disabled,canCancel,onLibrary,onSave,onCancel }:Props) {
  const [target,select]=useState<ImageKey>()
  const [mode,setMode]=useState<'anchors'|'keep'>('anchors')
  const [original,setOld]=useState<Vertex[]>([])
  const [updated,setNew]=useState<Vertex[]>([])
  const [preview,setPreview]=useState<{key:string;markers:Marker[]}>()
  const [progress,setProgress]=useState(false)
  const [error,setError]=useState('')
  const before=useMapImage(data.projectId,map)
  const after=useMapImage(data.projectId,target)
  const calibration: Calibration|undefined = mode==='keep' ? {kind:'keep'} :
    original.length===3 && updated.length===3 ?
      {kind:'anchors',old:[original[0],original[1],original[2]],new:[updated[0],updated[1],updated[2]]}:undefined
  const key=JSON.stringify([data.snapshot,target,calibration])
  const same=target?.assetVersionId===map.assetVersionId
  const checked=preview?.key===key?preview:undefined
  const locked=disabled||progress
  async function read() {
    if (!target||!calibration||same||!after.image||locked) return
    setProgress(true);setError('')
    try {
      const markers=await mapNative.preview({projectId:data.projectId,snapshot:data.snapshot,mapId:map.id,image:target,calibration})
      setPreview({key,markers})
    } catch (error) {
      setError(mapFailure(error))
    } finally {
      setProgress(false)
    }
  }
  return <div className="map-replacement">
    <div className="map-form-title"><h2>换图与坐标校准</h2><button type="button" disabled={!canCancel||progress} onClick={onCancel}>取消换图</button></div>
    <ImagePicker projectId={data.projectId} documentId={documentId} library={library} onLibrary={onLibrary}
      image={target} onImage={key=>{select(key);setNew([]);setError('')}} disabled={locked}/>
    {same && <p role="alert">请选择另一张图片或版本。</p>}
    <div className="map-replace-options" role="group" aria-label="校准方式">
      <button type="button" aria-pressed={mode==='anchors'} disabled={locked} onClick={()=>setMode('anchors')}>对应锚点</button>
      <button type="button" aria-pressed={mode==='keep'} disabled={locked} onClick={()=>setMode('keep')}>保留归一化坐标</button>
      {mode==='anchors' && <small>依相同顺序指定旧图和新图上三个不共线位置。</small>}
    </div>
    <div className="map-comparison">
      <div>
        <h3>当前图片</h3>
        <MapCanvas label="旧图校准" image={before.image} unavailable={before.error} retryImage={before.retry}
          markers={markers} anchors={mode==='anchors'?original:[]} compact
          onPoint={!locked && mode==='anchors' && original.length<3 ? point=>setOld([...original,point]):undefined}/>
        {mode==='anchors' && <><AnchorFields label="旧图锚点" points={original} update={setOld} disabled={locked}/>
          <button type="button" disabled={locked||!original.length} onClick={()=>setOld([])}>清空旧图锚点</button></>}
      </div>
      <div>
        <h3>新图片</h3>
        {target ? <MapCanvas label="新图校准" image={after.image} unavailable={after.error} retryImage={after.retry}
          markers={checked?.markers??[]} anchors={mode==='anchors'?updated:[]} compact
          onPoint={!locked && mode==='anchors' && updated.length<3 ? point=>setNew([...updated,point]):undefined}/>
          : <div className="map-no-image"><Icon name="image" size={22}/>选择新图片以预览</div>}
        {mode==='anchors' && <><AnchorFields label="新图锚点" points={updated} update={setNew} disabled={locked}/>
          <button type="button" disabled={locked||!updated.length} onClick={()=>setNew([])}>清空新图锚点</button></>}
      </div>
    </div>
    {error && <p role="alert" className="map-error">{error}</p>}
    <div className="map-form-actions">
      {checked && <span role="status">已核对 {checked.markers.length} 个标注</span>}
      <button type="button" disabled={locked||same||!target||!calibration||!after.image} onClick={()=>void read()}>预览校准</button>
      <button type="button" className="map-primary" disabled={locked||!checked||!target||!calibration||!after.image}
        onClick={()=>{if(target&&calibration&&checked&&after.image) onSave(target,calibration)}}>确认换图</button>
    </div>
  </div>
}
