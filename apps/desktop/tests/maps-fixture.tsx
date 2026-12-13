import { createRoot } from 'react-dom/client'
import { MapWorkspace } from '../src/maps/MapWorkspace'
import type { MapData, MapEdit } from '../src/maps/api'
import type { AssetLibrary } from '../src/assets/api'
import { picture } from './map-artwork'
import '../src/studio.css'

const id='map-test'
let revision=0
let guarded=false
let previewError=false
let delayWrite=false
let calls=0
let closes=0
let resume=()=>{}
const layout:MapData={projectId:id,snapshot:'initial',maps:[],layers:[],markers:[],
  worlds:[{id:'harbor',name:'雾港',worldId:null,archived:false}],lore:[{id:'bridge',name:'旧港浮桥',worldId:'harbor',archived:false}]}
let data=layout
const library:AssetLibrary={revision:1,assets:[],versions:[],references:[],targets:[]}
function addAsset(title:string,version:number,key:string) {
  if(!library.assets.some(a=>a.id==='picture')) library.assets.push({id:'picture',title,fileName:'合成港图.png',
    description:'',assetType:'image',mimeType:'image/png',fileSize:100,availability:'available',sha256:'a'.repeat(64),version,createdAt:1})
  library.versions.push({id:key,assetId:'picture',version,sourceName:title,mimeType:'image/png',fileSize:100,
    availability:'available',sha256:'a'.repeat(64),width:630,height:390,current:true,createdAt:version})
}
addAsset('潮岬记录',1,'original')
addAsset('潮岬记录',2,'replacement')


function navigate(edit:MapEdit,commandId:string) {
  const previousSnapshot=data.snapshot
  const next=structuredClone(data)
  const generated='record-'+(++revision)
  next.snapshot='snapshot-'+revision
  let recordId=generated
  switch(edit.kind) {
    case 'createMap':
      next.maps.push({id:generated,revision:1,...edit.fields,...edit.image})
      next.layers.push({id:generated+'-layer',mapId:generated,name:'地理标注',visible:true,order:0,revision:1})
      break
    case 'editMap':
      recordId=edit.mapId
      next.maps=next.maps.map(m=>m.id===recordId?{...m,...edit.fields,revision:m.revision+1}:m)
      break
    case 'saveLayer':
      if (edit.layerId) {
        recordId=edit.layerId
        next.layers=next.layers.map(l=>l.id===recordId?{...l,name:edit.name,visible:edit.visible,revision:l.revision+1}:l)
      } else next.layers.push({id:generated,mapId:edit.mapId,name:edit.name,visible:edit.visible,order:next.layers.length,revision:1})
      break
    case 'orderLayers':
      recordId=edit.mapId
      next.layers=edit.layerIds.map((id,order)=>({...next.layers.find(l=>l.id===id)!,order}))
      break
    case 'saveMarker':
      if(edit.markerId) {
        recordId=edit.markerId
        next.markers=next.markers.map(m=>m.id===recordId?{...m,...edit.fields,revision:m.revision+1}:m)
      } else next.markers.push({id:generated,mapId:edit.mapId,archived:false,revision:1,...edit.fields})
      break
    case 'archiveMarker':
      recordId=edit.markerId
      next.markers=next.markers.map(m=>m.id===recordId?{...m,archived:edit.archived}:m)
      break
    case 'replaceImage':
      recordId=edit.mapId
      next.maps=next.maps.map(m=>m.id===recordId?{...m,...edit.image,revision:m.revision+1}:m)
      break
  }
  data=next
  return {data,receipt:{commandId,projectId:id,previousSnapshot,snapshot:next.snapshot,recordId}}
}

Object.assign(window,{
  mapTest:{
    snapshot:()=>structuredClone({data,guarded,calls,closes,previewError}),
    delayed:()=>{delayWrite=true},release:()=>{delayWrite=false;resume()},broken:()=>{previewError=true},
  },
  __TAURI_INTERNALS__:{
    invoke:async(command:string,args:Record<string,any>)=>{
      switch(command) {
        case 'image_map_directory':
          if (preview.has('loading')) await new Promise(()=>{})
          return data
        case 'read_asset_library': return library
        case 'preview_asset_image':
          if(previewError) throw Error('合成图片无法读取。')
          return {assetId:args.assetId,versionId:args.versionId,mimeType:'image/png',bytesBase64:preview.has('truncated')&&args.versionId==='original'?picture(args.versionId).slice(0,48):picture(args.versionId),width:630,height:390}
        case 'pick_asset_file': return {token:'synthetic-token',name:'合成图.png',size:300}
        case 'release_asset_file': return
        case 'import_asset':
          addAsset('导入的合成图',3,'imported')
          return {...library,selectedAssetId:'picture',selectedVersionId:'imported'}
        case 'image_map_preview':
          if(args.request.snapshot!==data.snapshot) throw Error('REVISION_CONFLICT')
          return data.markers.map(marker=>({...marker}))
        case 'image_map_commit':
          if(args.request.snapshot!==data.snapshot) throw Error('REVISION_CONFLICT')
          calls++
          if(delayWrite) await new Promise<void>(resolve=>{resume=resolve})
          return navigate(args.request.edit,args.request.commandId)
        default: throw Error('Unexpected test command '+command)
      }
    },
  },
})
const preview=new URLSearchParams(location.search)
if(preview.has('broken'))previewError=true
if(preview.has('partial'))data={...data,maps:[{id:'partial',name:'不可用底图',description:'',worldId:null,loreEntityId:null,
  assetId:'picture',assetVersionId:'original',revision:1}]}
createRoot(document.getElementById('root')!).render(<main className="studio" data-theme={preview.has('light')?'light':'dark'}>
  <MapWorkspace projectId={id} documentId={preview.has('readonly')?'':'doc'} workId="work"
    onDirtyChange={dirty=>{guarded=dirty}} onClose={()=>{closes++}}/>
</main>)
