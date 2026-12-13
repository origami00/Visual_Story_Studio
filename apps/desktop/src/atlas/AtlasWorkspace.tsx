import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { MapCanvas } from '../maps/MapCanvas'
import { mapFailure, useMapImage, type Vertex } from '../maps/api'
import { PrecisionGeometry } from './PrecisionGeometry'
import { changedGeometry,sameVertices,stepGeometry,type GeometryHistory } from './geometryEdit'
import { FeatureEditor } from './FeatureEditor'
import { GeneratePanel } from './GeneratePanel'
import { SpatialPanel } from './SpatialPanel'
import { RiverPanel } from './RiverPanel'
import {RoadPanel} from './RoadPanel'
import {readAssetImage} from '../assets/preview'
import {
  asMarker,atlasNative,featureNames,featureTypeList,geometry,measurements,
  type AtlasData,type Edit,type Feature,type FeatureFields,type FeatureType,type Version,
} from './api'
import './atlas.css'

interface Props {projectId:string;documentId:string;workId:string;onClose:()=>void;onDirtyChange?:(dirty:boolean)=>void}
type Draft =
  | {kind:'create';mapId:string;name:string}
  | {kind:'feature';id:string|null;fields:FeatureFields}
  | {kind:'generate'}
  | {kind:'restore';version:Version}
const paint:Record<FeatureType,{stroke:string;fill:string}>={
  continent:{stroke:'#e6cd92',fill:'#bc9b4960'},island:{stroke:'#ffd895',fill:'#dd9b4658'},
  shoreline:{stroke:'#efe9d1',fill:'#ffffff00'},lake:{stroke:'#95ddfb',fill:'#2c9ed36f'},
  terrain:{stroke:'#bbde92',fill:'#88b66b55'},boundary:{stroke:'#e3adef',fill:'#ffffff00'},
  river:{stroke:'#69d8ff',fill:'#ffffff00'},road:{stroke:'#fda59e',fill:'#ffffff00'},
}

function written(next:AtlasData,edit:Edit,id:string){
  switch(edit.kind){
    case 'createAtlas':return next.atlases.some(item=>item.id===id&&item.mapId===edit.mapId)
    case 'saveFeature':return(!edit.featureId||edit.featureId===id)&&next.features.some(item=>
      item.id===id&&item.atlasId===edit.atlasId&&item.name===edit.fields.name&&item.vertices.length===edit.fields.vertices.length&&
      item.vertices.every((p,i)=>p.every((v,j)=>Math.abs(v-edit.fields.vertices[i][j])<=Number.EPSILON)))
    case 'archiveFeature':return edit.featureId===id&&next.features.some(item=>item.id===id&&item.archived===edit.archived)
    case 'restoreVersion':return edit.featureId===id&&next.features.some(item=>item.id===id)
    case 'confirmGeneration':return next.features.filter(item=>item.atlasId===edit.atlasId&&item.generationId===id).length===edit.recipe.count
  }
}

export function AtlasWorkspace({projectId,documentId,workId,onClose,onDirtyChange}:Props){
  const [loaded,publish]=useState<AtlasData>()
  const [attempt,retry]=useState(0)
  const [failure,setFailure]=useState('')
  const [atlasId,setAtlas]=useState('')
  const [featureId,selectFeature]=useState('')
  const [location,setLocation]=useState<{atlasId:string;featureId:string;snapshot:string;point:Vertex;label:string}>()
  const [route,setRoute]=useState<{atlasId:string;snapshot:string;points:Vertex[]}>()
  const [filter,setFilter]=useState<FeatureType|''>('')
  const [archived,showArchived]=useState(false)
  const [vertex,setVertex]=useState(-1)
  const [history,setHistory]=useState<GeometryHistory>({past:[],future:[]})
  const [coordinatesPending,setCoordinatesPending]=useState(false)
  const [guide,setGuide]=useState<Vertex>()
  const [verifying,setVerifying]=useState(false)
  const checkLock=useRef(false)
  const scope=JSON.stringify([projectId,documentId,workId])
  const latestScope=useRef(scope)
  useLayoutEffect(()=>{latestScope.current=scope},[scope])
  const alive=useRef(false)
  useLayoutEffect(()=>{alive.current=true;return ()=>{alive.current=false}},[])
  const [draft,setDraft]=useState<Draft>()
  const [pinned,pin]=useState('')
  const [candidates,setCandidates]=useState<FeatureFields[]>([])
  const [busy,markBusy]=useState(false)
  const waiting=useRef(false)
  const recovery=useRef<{key:string;id:string}|undefined>(undefined)
  const notify=useRef(onDirtyChange)
  useLayoutEffect(()=>{notify.current=onDirtyChange},[onDirtyChange])
  useLayoutEffect(()=>{notify.current?.(!!draft||busy)},[draft,busy,onDirtyChange])
  useLayoutEffect(()=>()=>notify.current?.(false),[])
  useEffect(()=>{
    let active=true
    atlasNative.read(projectId).then(data=>{
      if(data.projectId!==projectId)throw Error('所读图册不属于当前项目。')
      if(active)publish(data)
    }).catch(error=>{if(active)setFailure(mapFailure(error))})
    return ()=>{active=false}
  },[projectId,attempt])

  const data=loaded?.projectId===projectId?loaded:undefined
  const atlas=data?.atlases.find(item=>item.id===atlasId)??data?.atlases[0]
  const source=data?.maps.find(frame=>frame.id===atlas?.mapId)
  const obsolete=atlas&&source&&atlas.assetVersionId!==source.assetVersionId
  const features=data?.features.filter(feature=>feature.atlasId===atlas?.id)??[]
  const selected=features.find(feature=>feature.id===featureId)
  const focus=location?.atlasId===atlas?.id&&location?.featureId===featureId&&location?.snapshot===data?.snapshot&&!draft?location:undefined
  const visibleSelection=selected&&selected.archived===archived&&(!filter||selected.featureType===filter)
  const shown=features.filter(feature=>feature.archived===archived&&(!filter||feature.featureType===filter))
  const image=useMapImage(projectId,atlas)
  const sourceImage=useMapImage(projectId,draft?.kind==='create'?data?.maps.find(frame=>frame.id===draft.mapId):undefined)
  const activeRoute=route&&route.atlasId===atlas?.id&&route.snapshot===data?.snapshot&&!archived&&!draft&&!obsolete&&image.image?route:undefined
  const writable=!!documentId&&!!workId
  const stale=!!draft&&pinned!==data?.snapshot
  const locked=!writable||busy||stale||verifying
  const overlay=draft?.kind==='feature'?draft.fields:draft?.kind==='restore'?draft.version.fields:undefined
  const rendered=features.filter(feature=>!feature.archived&&(!filter||feature.featureType===filter))
    .map(feature=>asMarker(feature,feature.id,feature.atlasId))
  const colors: Record<string,{stroke:string;fill:string;dashed?:boolean}> =
    Object.fromEntries(features.map(feature=>[feature.id,paint[feature.featureType]]))
  if(activeRoute&&atlas&&activeRoute.points.length>1){
    const id='road-analysis-path'
    rendered.push(asMarker({name:'',description:'',featureType:'road',loreEntityId:null,vertices:activeRoute.points},id,atlas.id))
    colors[id]={stroke:'#4cf5ba',fill:'transparent',dashed:true}
  }
  for(const [i,candidate] of candidates.entries()){
    const id='candidate-'+i
    rendered.push(asMarker(candidate,id,atlas?.id??''))
    colors[id]={stroke:'#f1b7ff',fill:'#bc66dc5c',dashed:true}
  }

  function begin(next:Draft){
    if(!data||draft||waiting.current||checkLock.current||!writable)return
    setRoute(undefined)
    setHistory({past:[],future:[]});setCoordinatesPending(false);setGuide(undefined)
    setLocation(undefined);pin(data.snapshot);setDraft(next);setFailure('');setVertex(-1)
  }
  function cancel(){
    if(waiting.current||checkLock.current)return
    setDraft(undefined);setCandidates([]);setVertex(-1);setFailure('')
  }
  async function commit(edit:Edit){
    if(!data||!writable||waiting.current||checkLock.current||stale)return
    const key=JSON.stringify([documentId,workId,data.snapshot,edit])
    if(recovery.current?.key!==key)recovery.current={key,id:crypto.randomUUID()}
    const id=recovery.current.id
    waiting.current=true;markBusy(true);setFailure('')
    try{
      const {receipt,data:next}=await atlasNative.commit(documentId,{projectId,workId,snapshot:data.snapshot,commandId:id,edit})
      if(receipt.projectId!==projectId||next.projectId!==projectId||receipt.commandId!==id||
          receipt.previousSnapshot!==data.snapshot||receipt.snapshot===data.snapshot||receipt.snapshot!==next.snapshot||
          !written(next,edit,receipt.recordId)) throw Error('MIGRATION_COMMIT_UNKNOWN')
      if(edit.kind==='createAtlas'){setAtlas(receipt.recordId);selectFeature('');setFilter('')}
      if(edit.kind==='saveFeature') selectFeature(receipt.recordId)
      recovery.current=undefined
      publish(next);setDraft(undefined);setCandidates([]);setVertex(-1)
    }catch(error){
      setFailure(mapFailure(error))
      if((error instanceof Error?error.message:String(error))==='REVISION_CONFLICT')retry(n=>n+1)
    }finally{waiting.current=false;markBusy(false)}
  }
  function updateGeometry(vertices:Vertex[],nextVertex:number){
    if(draft?.kind!=='feature'||waiting.current||stale||sameVertices(draft.fields.vertices,vertices))return
    setHistory(h=>changedGeometry(h,{vertices:draft.fields.vertices,vertex}))
    setDraft(current=>current?.kind==='feature'?{...current,fields:{...current.fields,vertices}}:current)
    setVertex(nextVertex);setGuide(undefined)
  }
  function historyStep(redo:boolean){
    if(draft?.kind!=='feature'||locked||coordinatesPending)return
    const next=stepGeometry(history,{vertices:draft.fields.vertices,vertex},redo)
    if(!next)return
    setHistory(next.history);setVertex(next.restored.vertex);setGuide(undefined)
    setDraft({...draft,fields:{...draft.fields,vertices:next.restored.vertices}})
  }
  async function verifyTarget(target:Feature){
    if(!data||!atlas||draft?.kind!=='feature'||locked||waiting.current||checkLock.current)return false
    checkLock.current=true;setVerifying(true)
    try{
      const fresh=await atlasNative.read(projectId)
      if(!alive.current||latestScope.current!==scope)return false
      if(fresh.projectId!==projectId)throw Error('来源图册不属于当前项目。')
      const frame=fresh.atlases.find(a=>a.id===atlas.id)
      if(fresh.snapshot!==pinned||!frame||frame.assetId!==atlas.assetId||frame.assetVersionId!==atlas.assetVersionId||
        !fresh.features.some(f=>f.id===target.id&&f.atlasId===atlas.id&&!f.archived&&f.revision===target.revision)){
        publish(fresh);setFailure('参照对象或固定底图已变化，草稿保留在窗口中。');return false
      }
      return true
    }catch(error){if(alive.current&&latestScope.current===scope)setFailure(mapFailure(error));return false}
    finally{checkLock.current=false;if(alive.current)setVerifying(false)}
  }
  async function verifyRoads(){
    if(!data||!atlas||!source||obsolete||!image.image||draft||waiting.current||checkLock.current)return false
    checkLock.current=true;setVerifying(true);setFailure('')
    try{
      const verified=await readAssetImage(projectId,atlas.assetId,atlas.assetVersionId).catch(()=>{
        throw Error('未能核验图册的固定图片版本，请重新读取图片后重试。')
      })
      const fresh=await atlasNative.read(projectId)
      if(!alive.current||latestScope.current!==scope)return false
      if(fresh.projectId!==projectId)throw Error('来源图册不属于当前项目。')
      const frame=fresh.atlases.find(a=>a.id===atlas.id)
      const currentMap=fresh.maps.find(m=>m.id===atlas.mapId)
      if(fresh.snapshot!==data.snapshot||frame?.assetId!==atlas.assetId||frame.assetVersionId!==atlas.assetVersionId||
         currentMap?.assetId!==atlas.assetId||currentMap.assetVersionId!==atlas.assetVersionId){
        publish(fresh);throw Error('已保存的道路或底图已更新，请重新核对路径。')
      }
      if(verified.src!==image.image.src)throw Error('无法核对固定底图。')
      return true
    }catch(error){
      if(alive.current&&latestScope.current===scope){setRoute(undefined);setLocation(undefined);setFailure(mapFailure(error))}
      return false
    }finally{checkLock.current=false;if(alive.current)setVerifying(false)}
  }
  function add(point:Vertex){
    if(draft?.kind!=='feature'||locked)return
    const existing=draft.fields.vertices
    if(vertex<0&&existing.length>=512)return
    const vertices=vertex<0?[...existing,point]:existing.map((item,i)=>i===vertex?point:item)
    updateGeometry(vertices,vertex)
  }

  return <section className="map-workspace atlas-workspace" aria-label="高级地理编辑器" onKeyDown={event=>{
    event.stopPropagation()
    const el=event.target as HTMLElement
    if(draft?.kind!=='feature'||event.nativeEvent.isComposing||event.repeat||(!event.ctrlKey&&!event.metaKey)||
       el.closest('input,textarea,select,[contenteditable=true]'))return
    const key=event.key.toLowerCase()
    if(key==='z'||key==='y'){event.preventDefault();historyStep(key==='y'||event.shiftKey)}
  }}>
    <header className="map-top">
      <h1><Icon name="world" size={18}/>地理编辑器</h1>
      {data&&<select aria-label="当前图册" value={atlas?.id??''} disabled={!!draft||busy||verifying}
        onChange={e=>{setRoute(undefined);setAtlas(e.target.value);selectFeature('');setFilter('');setLocation(undefined)}}>
        {!atlas&&<option value="">没有图册</option>}
        {data.atlases.map(item=><option key={item.id} value={item.id}>{item.name}</option>)}
      </select>}
      <button type="button" disabled={!writable||!data?.maps.length||!!draft||busy}
        onClick={()=>{const frame=data?.maps.find(map=>!data.atlases.some(a=>a.mapId===map.id&&a.assetVersionId===map.assetVersionId))
          begin({kind:'create',mapId:frame?.id??'',name:frame?frame.name+'图册':''})
        }}><Icon name="plus" size={15}/>新建图册</button>
      <button type="button" aria-label="返回写作" disabled={!!draft||busy} onClick={onClose}><Icon name="close" size={15}/>返回写作</button>
    </header>
    {!writable&&<p className="map-notice">打开作品正文后可以编辑地理对象。</p>}
    {failure&&<div className="map-error" role="alert">{failure}
      {!draft&&<button type="button" onClick={()=>{setFailure('');retry(n=>n+1)}}>重新读取</button>}
    </div>}
    {stale&&<p className="map-notice" role="status">图册已更新。当前输入仍在窗口中。</p>}
    {obsolete&&<p className="map-notice">项目地图已换图。此图册仍使用创建时的固定底图。</p>}
    {!data?<div className="map-empty" role="status">{failure?'图册暂不可用。':'正在读取图册…'}</div>:
      draft?.kind==='create'?<div className="map-meta-view">
        <h2>从项目地图建立图册</h2>
        <label>来源地图<select aria-label="图册来源地图" value={draft.mapId} disabled={locked} onChange={e=>setDraft({...draft,mapId:e.target.value})}>
          <option value="">选择项目地图</option>
          {data.maps.map(map=><option key={map.id} value={map.id}
            disabled={data.atlases.some(a=>a.mapId===map.id&&a.assetVersionId===map.assetVersionId)}>{map.name}</option>)}
        </select></label>
        <label>图册名称<input aria-label="图册名称" value={draft.name} maxLength={200} readOnly={locked}
          onChange={e=>setDraft({...draft,name:e.target.value})}/></label>
        {draft.mapId&&<MapCanvas label="图册来源图片" markers={[]} image={sourceImage.image} unavailable={sourceImage.error}
          retryImage={sourceImage.retry} compact/>}
        <div className="map-form-actions">
          <button type="button" onClick={cancel} disabled={busy}>取消新建</button>
          <button type="button" className="map-primary" disabled={locked||!draft.mapId||!draft.name.trim()||!sourceImage.image}
            onClick={()=>void commit({kind:'createAtlas',mapId:draft.mapId,name:draft.name})}>创建图册</button>
        </div>
      </div> : !atlas ? <div className="map-empty"><Icon name="world" size={31}/>
          <h2>项目还没有高级图册</h2><p>{data.maps.length?'可从已有图片地图建立图册。':'先在图片地图工作区创建一张地图。'}</p></div> :
        <div className="map-layout atlas-layout">
          <div className="map-artboard">
            <div className="map-tools">
              <strong>{atlas.name}</strong><small>{candidates.length ? '虚线 · 尚未确认' : source?.name}</small>
              <button type="button" disabled={locked||!!draft||!image.image} onClick={()=>begin({kind:'generate'})}>
                <Icon name="grid" size={15}/>生成地理对象</button>
            </div>
            <MapCanvas label={atlas.name+' 图面'} markers={rendered} colors={colors} selected={featureId} focusAt={focus}
              pending={overlay?{geometryKind:geometry(overlay.featureType),vertices:overlay.vertices}:undefined}
              anchors={draft?.kind==='feature'?[draft.fields.vertices[vertex],guide].filter((v):v is Vertex=>!!v):
                activeRoute?.points.length?[activeRoute.points[0],...activeRoute.points.slice(-1).filter(p=>p!==activeRoute.points[0])]:[]}
              image={image.image} unavailable={image.error} retryImage={image.retry}
              onPoint={draft?.kind==='feature'&&!locked&&!coordinatesPending?add:undefined}/>
            {activeRoute&&<output className="atlas-position" aria-label="图面路径高亮">路径高亮 · {activeRoute.points.length-1} 段</output>}
            {focus&&image.image&&<output className="atlas-position" aria-live="polite">
              {focus.label} · X {focus.point[0].toFixed(6)} · Y {focus.point[1].toFixed(6)}
            </output>}
            <div className="map-draw-tools atlas-tools" role="group" aria-label="新增矢量地理对象">
              {featureTypeList.map(kind=><button type="button" key={kind} disabled={locked||!!draft||!image.image}
                onClick={()=>begin({kind:'feature',id:null,fields:{
                  featureType:kind,vertices:[],loreEntityId:null,name:'',description:'',
                }})}>{featureNames[kind]}</button>)}
            </div>
          </div>
          <aside className="map-side" aria-label="地理对象和分析">
            {draft?.kind==='feature'?<FeatureEditor data={data} fields={draft.fields} vertex={vertex} onVertex={setVertex}
              disabled={locked} saving={busy||verifying} onGeometry={updateGeometry} coordinatesPending={coordinatesPending} previewPending={!!guide} onPending={setCoordinatesPending} onChange={fields=>setDraft({...draft,fields})} onCancel={cancel}
              onSave={()=>void commit({kind:'saveFeature',atlasId:atlas.id,featureId:draft.id,fields:draft.fields})}>
              <div className="atlas-geometry-history" role="group" aria-label="草稿几何历史">
                <button type="button" disabled={locked||coordinatesPending||!history.past.length} onClick={()=>historyStep(false)}>撤销顶点修改</button>
                <button type="button" disabled={locked||coordinatesPending||!history.future.length} onClick={()=>historyStep(true)}>重做顶点修改</button></div>
              <PrecisionGeometry fields={draft.fields} vertex={vertex} targets={features.filter(f=>f.id!==draft.id&&!f.archived)}
                size={image.image} imageVersion={atlas.assetVersionId} disabled={locked||coordinatesPending}
                update={updateGeometry} guide={setGuide} verify={verifyTarget}/></FeatureEditor>:
            draft?.kind==='generate'?<GeneratePanel data={data} atlasId={atlas.id} disabled={locked} saving={busy}
              onCandidates={setCandidates} onCancel={cancel}
              onConfirm={(recipe,token)=>void commit({kind:'confirmGeneration',atlasId:atlas.id,recipe,token})}/>:
            draft?.kind==='restore'?<div className="map-marker-form">
              <h2>恢复历史几何</h2>
              <p>{draft.version.fields.name} · 版本 {draft.version.revision}</p>
              <p>确认后追加一个新版本，保留原有历史。</p>
              <div className="map-form-actions">
                <button type="button" onClick={cancel} disabled={busy}>取消恢复</button>
                <button type="button" className="map-primary" disabled={locked}
                  onClick={()=>void commit({kind:'restoreVersion',atlasId:atlas.id,featureId:draft.version.featureId,versionId:draft.version.id})}>确认恢复几何</button>
              </div>
            </div>:
            <section className="atlas-list">
              <div className="map-side-title"><h2>地理对象</h2>
                <label className="map-inline"><input type="checkbox" checked={archived} disabled={verifying} onChange={e=>{setRoute(undefined);showArchived(e.target.checked)}}/>已归档</label>
              </div>
              <select aria-label="筛选地理类型" disabled={verifying} value={filter} onChange={e=>{setFilter(e.target.value as FeatureType|'');setLocation(undefined)}}>
                <option value="">全部类型</option>
                {featureTypeList.map(type=><option key={type} value={type}>{featureNames[type]}</option>)}
              </select>
              {shown.map(feature=><button type="button" key={feature.id} disabled={verifying} aria-pressed={featureId===feature.id}
                className="map-marker-row" onClick={()=>{setLocation(undefined);selectFeature(feature.id)}}>
                <span>{feature.name}</span><small>{featureNames[feature.featureType]}</small></button>)}
              {!shown.length&&<p>当前范围没有地理对象。</p>}
              {visibleSelection&&<Details feature={selected} image={image.image} versions={data.history.filter(v=>v.featureId===selected.id)}
                lore={data.lore.find(lore=>lore.id===selected.loreEntityId)?.name}
                onArchive={locked?undefined:()=>void commit({kind:'archiveFeature',atlasId:atlas.id,featureId:selected.id,archived:!selected.archived})}
                onEdit={locked||selected.archived?undefined:()=>begin({kind:'feature',id:selected.id,fields:{
                  featureType:selected.featureType,vertices:selected.vertices,description:selected.description,
                  loreEntityId:selected.loreEntityId,name:selected.name,
                }})}
                onRestore={locked||selected.archived?undefined:version=>begin({kind:'restore',version})}/>}
              {visibleSelection&&!archived&&<SpatialPanel key={selected.id} current={selected} features={features}
                image={image.image} onClear={()=>setLocation(undefined)} onLocate={(point,label)=>setLocation({atlasId:atlas.id,featureId:selected.id,snapshot:data.snapshot,point,label})}/>}
              {!archived&&<RoadPanel key={'roads-'+atlas.id+data.snapshot} features={features} atlasId={atlas.id} image={image.image}
                obsolete={!source||!!obsolete} busy={busy||verifying} verify={verifyRoads}
                onPath={points=>setRoute(points.length?{atlasId:atlas.id,snapshot:data.snapshot,points}:undefined)}
                onLocate={({road,index},label)=>{setFilter('road');selectFeature(road.id);setLocation({atlasId:atlas.id,featureId:road.id,snapshot:data.snapshot,point:road.vertices[index],label})}}/>}
              {!archived&&<RiverPanel key={atlas.id+data.snapshot} features={features} image={image.image}
                onLocate={(id,point,label)=>{setFilter('');selectFeature(id);setLocation({atlasId:atlas.id,featureId:id,snapshot:data.snapshot,point,label})}}/>}
            </section>}
          </aside>
        </div>}
  </section>
}

function Details({feature,image,versions,lore,onArchive,onEdit,onRestore}:{feature:Feature;image?:{width:number;height:number};
  versions:Version[];lore?:string;onArchive?:()=>void;onEdit?:()=>void;onRestore?:(version:Version)=>void}){
  const measured=measurements(feature,image?.width??0,image?.height??0)
  return <div className="map-marker-detail atlas-details">
    <strong>{feature.name}</strong><small>{featureNames[feature.featureType]} · 修订 {feature.revision}</small>
    {feature.description&&<p>{feature.description}</p>}
    {lore&&<p><Icon name="link" size={14}/>{lore}</p>}
    <dl aria-label="地理度量">
      <dt>顶点</dt><dd>{feature.vertices.length}</dd>
      <dt>{measured.ratio===null?'路径长度':'边界长度'}</dt><dd>{measured.length===null?'等待底图尺寸':measured.length.toFixed(1)+' 像素'}</dd>
      {measured.ratio!==null&&<><dt>占图面面积</dt><dd>{(measured.ratio*100).toFixed(2)}%</dd></>}
    </dl>
    <div className="map-form-actions">
      {onEdit&&<button type="button" onClick={onEdit}>编辑地理对象</button>}
      {onArchive&&<button type="button" onClick={onArchive}>{feature.archived?'恢复地理对象':'归档地理对象'}</button>}
    </div>
    <details>
      <summary>版本记录</summary>
      <ul>{versions.map(version=><li key={version.id}>
        <span>版本 {version.revision} · {version.reason}</span>
        {onRestore&&version.revision<feature.revision&&<button type="button" onClick={()=>onRestore(version)}
          aria-label={'预览恢复版本 '+version.revision}>预览恢复</button>}
      </li>)}</ul>
    </details>
  </div>
}
