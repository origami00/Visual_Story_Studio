import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { readAssetLibrary, type AssetLibrary } from '../assets/api'
import {MarkerLinks,MarkerLinkForm} from './MarkerLinks'
import { MapCanvas } from './MapCanvas'
import { ImagePicker, MarkerForm, MetadataFields, type CoordinateInput } from './MapForms'
import { Replacement } from './Replacement'
import {
  geometryNames,mapFailure,mapNative,useMapImage,type Geometry,type ImageKey,type Layer,
  type MapData,type MapEdit,type MarkerLink,type MapFields,type Marker,type MarkFields,type Vertex,
} from './api'

interface Props {
  initialSearch?:{data:MapData;mapId:string;layerId:string;markerId:string}
  projectId:string
  documentId:string
  workId:string
  onClose:()=>void
  onDirtyChange?:(dirty:boolean)=>void
}
type Draft =
  | { kind:'create'; fields:MapFields; image?:ImageKey }
  | { kind:'metadata'; fields:MapFields }
  | { kind:'layer'; layerId:string|null; name:string;visible:boolean }
  | { kind:'marker'; markerId:string|null; fields:MarkFields }
  | { kind:'link'; marker:Marker; old?:MarkerLink }
  | { kind:'replace' }
const emptyFields = {name:'',description:'',worldId:null,loreEntityId:null}
const emptyAssets: AssetLibrary = {revision:0,assets:[],versions:[],references:[],targets:[]}

function acknowledged(next:MapData, edit:MapEdit, id:string) {
  switch (edit.kind) {
    case 'createMap': return next.maps.some(m=>m.id===id && m.assetVersionId===edit.image.assetVersionId)
    case 'editMap': return id===edit.mapId && next.maps.some(m=>m.id===id && m.name===edit.fields.name)
    case 'saveLayer': return (!edit.layerId || edit.layerId===id) && next.layers.some(l=>l.id===id && l.mapId===edit.mapId && l.visible===edit.visible)
    case 'orderLayers': return id===edit.mapId &&
      JSON.stringify(next.layers.filter(l=>l.mapId===id).map(l=>l.id))===JSON.stringify(edit.layerIds)
    case 'saveMarker': return (!edit.markerId || edit.markerId===id) && next.markers.some(m=>m.id===id && m.mapId===edit.mapId && m.name===edit.fields.name)
    case 'linkMarker': return next.storyLinks?.some(link=>link.id===id && link.markerId===edit.markerId &&
      link.mapId===edit.mapId && link.targetType===edit.target.targetType && link.targetId===edit.target.targetId &&
      link.targetRevision===edit.target.targetRevision && link.usageRole===edit.target.usageRole)===true
    case 'unlinkMarker': return id===edit.linkId && !next.storyLinks?.some(link=>link.id===id)
    case 'archiveMarker': return id===edit.markerId && next.markers.some(m=>m.id===id && m.mapId===edit.mapId && m.archived===edit.archived)
    case 'replaceImage': return id===edit.mapId && next.maps.some(m=>m.id===id && m.assetVersionId===edit.image.assetVersionId)
  }
}

export function MapWorkspace({projectId,documentId,workId,onClose,onDirtyChange,initialSearch}:Props) {
  const [origin]=useState(initialSearch)
  const [available,setData]=useState<MapData|undefined>(origin?.data)
  const [library,setLibrary]=useState<AssetLibrary>()
  const [error,setError]=useState('')
  const [assetsError,setAssetsError]=useState('')
  const [reloading,reload]=useState(0)
  const [selected,setSelected]=useState(origin?.mapId??'')
  const [layerId,setLayer]=useState(origin?.layerId??'')
  const [markerId,setMarker]=useState(origin?.markerId??'')
  const [showArchive,showArchived]=useState(false)
  const [draft,setDraft]=useState<Draft>()
  const [coordinates,setCoordinates]=useState<CoordinateInput>(['',''])
  const coordinatesPending=draft?.kind==='marker'&&coordinates.some(value=>value!=='')
  const [startSnapshot,pin]=useState('')
  const [busy,markBusy]=useState(false)
  const saving=useRef(false)
  const request=useRef<{key:string;id:string}|undefined>(undefined)
  const pickerCleanup=useRef(onDirtyChange)
  useLayoutEffect(()=>{pickerCleanup.current=onDirtyChange},[onDirtyChange])
  useLayoutEffect(()=>{pickerCleanup.current?.(!!draft||busy)},[draft,busy,onDirtyChange])
  useLayoutEffect(()=>()=>pickerCleanup.current?.(false),[])
  const data=available?.projectId===projectId?available:undefined
  const map=data?.maps.find(record=>record.id===selected)??(origin&&selected===origin.mapId?undefined:data?.maps[0])
  const layers=data?.layers.filter(layer=>layer.mapId===map?.id)??[]
  const activeLayer=layers.find(layer=>layer.id===layerId)??layers[0]
  const markers=data?.markers.filter(marker=>marker.mapId===map?.id)??[]
  const selectedMarker=markers.find(marker=>marker.id===markerId)
  const visible=new Set(layers.filter(l=>l.visible).map(l=>l.id))
  const visibleMarkers=markers.filter(marker=>visible.has(marker.layerId))
  const mapImage=useMapImage(projectId,map)
  const draftImage=useMapImage(projectId,draft?.kind==='create'?draft.image:undefined)
  const writable=!!documentId&&!!workId
  const stale=!!draft && data?.snapshot!==startSnapshot
  const locked=busy||stale||!writable

  useEffect(()=>{
    let alive=true
    if(!origin||reloading>0)mapNative.read(projectId).then(next=>{
      if (next.projectId!==projectId) throw new Error('地图不属于当前项目。')
      if(alive) setData(next)
    }).catch(reason=>{if(alive) setError(mapFailure(reason))})
    readAssetLibrary(projectId).then(next=>{
      if(alive){setLibrary(next);setAssetsError('')}
    }).catch(reason=>{if(alive)setAssetsError(mapFailure(reason))})
    return ()=>{alive=false}
  },[projectId,reloading,origin])

  function begin(form:Draft) {
    if (!data||!writable||saving.current||draft) return
    setCoordinates(['','']);setError('');pin(data.snapshot);setDraft(form)
  }
  function cancel() {
    if(saving.current) return
    setError('');setDraft(undefined)
  }
  async function commit(edit:MapEdit) {
    if (!writable || !data || saving.current || stale || coordinatesPending) return
    const key=JSON.stringify([documentId,workId,data.snapshot,edit])
    if (request.current?.key!==key) request.current={key,id:crypto.randomUUID()}
    const commandId=request.current.id
    saving.current=true
    markBusy(true);setError('')
    try {
      const result=await mapNative.commit(documentId,{projectId,workId,commandId,snapshot:data.snapshot,edit})
      const { data:next,receipt }=result
      if (receipt.commandId!==commandId || receipt.projectId!==projectId || next.projectId!==projectId ||
          receipt.previousSnapshot!==data.snapshot || receipt.snapshot===data.snapshot || next.snapshot!==receipt.snapshot ||
          !acknowledged(next,edit,receipt.recordId)) throw new Error('MIGRATION_COMMIT_UNKNOWN')
      request.current=undefined
      setData(next)
      if (edit.kind==='createMap') {setSelected(receipt.recordId);setMarker('');setLayer('')}
      if (edit.kind==='saveMarker') setMarker(receipt.recordId)
      if (edit.kind==='saveLayer') setLayer(receipt.recordId)
      setDraft(undefined)
    } catch (reason) {
      setError(mapFailure(reason))
      if ((reason instanceof Error?reason.message:reason)==='REVISION_CONFLICT') reload(n=>n+1)
    } finally {
      saving.current=false
      markBusy(false)
    }
  }
  function startMarker(geometryKind:Geometry) {
    if (!activeLayer || !mapImage.image) return
    begin({kind:'marker',markerId:null,fields:{geometryKind,layerId:activeLayer.id,vertices:[],name:'',note:'',loreEntityId:null}})
  }
  function addPoint(vertex:Vertex) {
    if (draft?.kind!=='marker'||locked||coordinatesPending) return
    const {fields}=draft
    const vertices=fields.geometryKind==='point'?[vertex]:[...fields.vertices,vertex]
    if (vertices.length<=512) setDraft({...draft,fields:{...fields,vertices}})
  }
  function reorder(layer:Layer,by:number) {
    if(!map) return
    const ids=layers.map(l=>l.id), from=ids.indexOf(layer.id), next=from+by
    if(next<0||next>=ids.length) return
    ids.splice(from,1);ids.splice(next,0,layer.id)
    void commit({kind:'orderLayers',mapId:map.id,layerIds:ids})
  }

  return <section className="map-workspace" aria-label="图片地图" onKeyDown={event=>event.stopPropagation()}>
    <header className="map-top">
      <h1><Icon name="map" size={18}/>图片地图</h1>
      {data && <select aria-label="当前地图" value={map?.id??''} disabled={!!draft||busy}
        onChange={e=>{setSelected(e.target.value);setMarker('');setLayer('')}}>
        {!map && <option value="">没有地图</option>}
        {data.maps.map(entry=><option key={entry.id} value={entry.id}>{entry.name}</option>)}
      </select>}
      <button type="button" disabled={!data||!!draft||busy||!library||!writable}
        onClick={()=>begin({kind:'create',fields:emptyFields})}><Icon name="plus" size={14}/>新建地图</button>
      <button type="button" aria-label="返回写作" disabled={!!draft||busy} onClick={onClose}>
        <Icon name="close" size={15}/><span>返回写作</span>
      </button>
    </header>
    {!writable && <p className="map-notice">打开一份作品正文后可以编辑地图。</p>}
    {error && <div className="map-error" role="alert">{error}
      {!draft && <button type="button" disabled={busy} onClick={()=>{setError('');reload(n=>n+1)}}>重新读取</button>}
    </div>}
    {assetsError && <p className="map-notice" role="status">图片目录暂不可用。{assetsError}</p>}
    {stale && <p className="map-notice" role="status">当前草稿仍在窗口中。取消编辑后可重新打开最新记录。</p>}
    {!data ? <div className="map-empty" role="status">{error?'地图资料暂不可用。':'正在读取项目地图…'}</div> :
      draft?.kind==='replace' && map ? <Replacement map={map} data={data} markers={visibleMarkers}
        library={library??emptyAssets} documentId={documentId} onLibrary={setLibrary} disabled={locked}
        canCancel={!busy} onCancel={cancel} onSave={(image,calibration)=>void commit({kind:'replaceImage',mapId:map.id,image,calibration})}/> :
      draft?.kind==='create' || draft?.kind==='metadata' ? <div className="map-meta-view">
        <div className="map-form-title"><h2>{draft.kind==='create'?'新建地图':'地图档案'}</h2></div>
        <MetadataFields worlds={data.worlds} lore={data.lore} value={draft.fields}
          onChange={fields=>setDraft({...draft,fields})} disabled={locked}/>
        {draft.kind==='create' && <>
          <ImagePicker projectId={projectId} documentId={documentId} library={library??emptyAssets}
            onLibrary={setLibrary} onImage={image=>setDraft({...draft,image})} image={draft.image} disabled={locked}/>
          {draft.image && <MapCanvas label="所选地图图片" image={draftImage.image} unavailable={draftImage.error}
            retryImage={draftImage.retry} markers={[]} compact/>}
        </>}
        <div className="map-form-actions">
          <button type="button" onClick={cancel} disabled={busy}>取消编辑</button>
          <button type="button" className="map-primary" disabled={locked||!draft.fields.name.trim()||
            (draft.kind==='create'&&!draftImage.image)} onClick={()=>{
            if(draft.kind==='create'&&draft.image) void commit({kind:'createMap',fields:draft.fields,image:draft.image})
            if(draft.kind==='metadata'&&map) void commit({kind:'editMap',mapId:map.id,fields:draft.fields})
          }}>{draft.kind==='create'?'创建地图':'保存地图'}</button>
        </div>
      </div> : !map ? <div className="map-empty"><Icon name="map" size={31}/>
        <h2>项目还没有地图</h2><p>新建地图时可选择项目图片或导入新图片。</p></div> :
      <div className="map-layout">
        <div className="map-artboard">
          <div className="map-tools" role="group" aria-label="地图工具">
            <strong>{map.name}</strong>
            <small>{data.worlds.find(w=>w.id===map.worldId)?.name??'项目通用'}</small>
            <button type="button" disabled={!writable||!!draft||busy} onClick={()=>begin({kind:'metadata',fields:{
              name:map.name,description:map.description,worldId:map.worldId,loreEntityId:map.loreEntityId,
            }})}>地图档案</button>
            <button type="button" disabled={!writable||!!draft||busy||!library} onClick={()=>begin({kind:'replace'})}>换图</button>
          </div>
          <MapCanvas label={map.name+' 图面'} image={mapImage.image} unavailable={mapImage.error} retryImage={mapImage.retry}
            markers={visibleMarkers} selected={markerId} pending={draft?.kind==='marker'?draft.fields:undefined}
            onPoint={draft?.kind==='marker'&&!locked&&!coordinatesPending?addPoint:undefined}/>
          <div className="map-draw-tools" role="group" aria-label="新增标注">
            {(['point','line','area'] as const).map(kind=><button key={kind} type="button"
              aria-pressed={draft?.kind==='marker'&&draft.fields.geometryKind===kind}
              disabled={!writable||!!draft||busy||!activeLayer||!mapImage.image} onClick={()=>startMarker(kind)}>
              <Icon name={kind==='point'?'pin':kind==='line'?'graph':'layers'} size={15}/>{geometryNames[kind]}标注
            </button>)}
          </div>
        </div>
        <aside className="map-side" aria-label="图层与标注">
          {draft?.kind==='link' ? <MarkerLinkForm projectId={projectId} documentId={documentId}
            marker={draft.marker} old={draft.old} locked={locked} busy={busy} cancel={cancel}
            submit={edit=>void commit(edit)}/> : draft?.kind==='marker' ? <MarkerForm input={coordinates} onInput={setCoordinates} layers={layers} lore={data.lore} worlds={data.worlds}
            fields={draft.fields} disabled={locked} onChange={fields=>setDraft({...draft,fields})}
            onSave={()=>void commit({kind:'saveMarker',mapId:map.id,markerId:draft.markerId,fields:draft.fields})} onCancel={cancel} canCancel={!busy}/> : <>
            <section className="map-layer-list">
              <div className="map-side-title"><h2><Icon name="layers" size={15}/>图层</h2>
                <button type="button" disabled={!writable||!!draft||busy}
                  onClick={()=>begin({kind:'layer',layerId:null,name:'',visible:true})}>新建图层</button></div>
              {layers.map((layer,index)=><div className="map-layer" key={layer.id} data-current={activeLayer?.id===layer.id}>
                <button type="button" aria-label={'选择图层 '+layer.name} aria-pressed={activeLayer?.id===layer.id}
                  disabled={!!draft||busy} onClick={()=>setLayer(layer.id)}>{layer.name}</button>
                <button type="button" aria-label={'显示图层 '+layer.name} aria-pressed={layer.visible}
                  disabled={!writable||!!draft||busy} onClick={()=>void commit({kind:'saveLayer',mapId:map.id,layerId:layer.id,name:layer.name,visible:!layer.visible})}>
                  <Icon name="view" size={14}/></button>
                <button type="button" aria-label={'编辑图层 '+layer.name} disabled={!writable||!!draft||busy}
                  onClick={()=>begin({kind:'layer',layerId:layer.id,name:layer.name,visible:layer.visible})}><Icon name="pen" size={13}/></button>
                <button type="button" aria-label={'上移图层 '+layer.name} disabled={!writable||!!draft||busy||index===0}
                  onClick={()=>reorder(layer,-1)}><Icon name="up" size={14}/></button>
                <button type="button" aria-label={'下移图层 '+layer.name} disabled={!writable||!!draft||busy||index===layers.length-1}
                  onClick={()=>reorder(layer,1)}><Icon name="down" size={14}/></button>
              </div>)}
              {draft?.kind==='layer' && <form className="map-layer-form" onSubmit={e=>{
                e.preventDefault()
                if(!locked&&draft.name.trim())
                  void commit({kind:'saveLayer',mapId:map.id,layerId:draft.layerId,name:draft.name,visible:draft.visible})
              }}>
                <label>图层名称<input aria-label="图层名称" value={draft.name} autoFocus maxLength={200} disabled={locked}
                  onChange={e=>setDraft({...draft,name:e.target.value})}/></label>
                <div className="map-form-actions">
                  <button type="button" disabled={busy} onClick={cancel}>取消图层编辑</button>
                  <button className="map-primary" type="submit" disabled={locked||!draft.name.trim()}>保存图层</button>
                </div>
              </form>}
            </section>
            <section className="map-marker-list">
              <div className="map-side-title"><h2><Icon name="pin" size={15}/>标注</h2>
                <label className="map-inline"><input type="checkbox" checked={showArchive} onChange={e=>showArchived(e.target.checked)}/>已归档</label></div>
              {markers.filter(m=>m.archived===showArchive).map(marker=><button type="button" key={marker.id}
                className="map-marker-row" aria-pressed={marker.id===markerId} disabled={!!draft||busy}
                onClick={()=>setMarker(marker.id)}><span>{marker.name}</span><small>{geometryNames[marker.geometryKind]}</small></button>)}
              {!markers.some(m=>m.archived===showArchive) && <p>{showArchive?'没有归档标注。':'还没有标注。'}</p>}
              {selectedMarker && selectedMarker.archived===showArchive && <MarkerDetail marker={selectedMarker} layers={layers} data={data}
                edit={!writable||!!draft||busy||selectedMarker.archived?undefined:()=>begin({kind:'marker',markerId:selectedMarker.id,fields:{
                  name:selectedMarker.name,note:selectedMarker.note,geometryKind:selectedMarker.geometryKind,
                  vertices:selectedMarker.vertices,loreEntityId:selectedMarker.loreEntityId,layerId:selectedMarker.layerId,
                }})} archive={!writable||!!draft||busy?undefined:()=>void commit({
                  kind:'archiveMarker',mapId:map.id,markerId:selectedMarker.id,archived:!selectedMarker.archived,
                })}/>}
              {selectedMarker && selectedMarker.archived===showArchive && <MarkerLinks marker={selectedMarker}
                links={data.storyLinks??[]} disabled={!writable||!!draft||busy}
                link={()=>begin({kind:'link',marker:selectedMarker})}
                unlink={old=>begin({kind:'link',marker:selectedMarker,old})}/>}
            </section>
          </>}
        </aside>
      </div>}
  </section>
}

function MarkerDetail({marker,layers,data,edit,archive}:{marker:Marker;layers:Layer[];data:MapData;edit?:()=>void;archive?:()=>void}) {
  const entity=data.lore.find(row=>row.id===marker.loreEntityId)
  return <div className="map-marker-detail" data-entity-kind="mapMarker" data-entity-id={marker.id}>
    <strong data-search-field="title">{marker.name}</strong>
    <small>{layers.find(layer=>layer.id===marker.layerId)?.name} · {marker.vertices.length} 个坐标</small>
    {entity&&<p><Icon name="link" size={14}/>{entity.name}{entity.archived?' · 已归档':''}</p>}
    {marker.note&&<p data-search-field="description">{marker.note}</p>}
    <div className="map-form-actions">
      {edit&&<button type="button" onClick={edit}>编辑标注</button>}
      {archive&&<button type="button" onClick={archive}>{marker.archived?'恢复标注':'归档标注'}</button>}
    </div>
  </div>
}
