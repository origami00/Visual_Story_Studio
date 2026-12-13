import type {Project} from '../native'
import {mapNative} from '../maps/api'
import {readAssetLibrary} from '../assets/api'
import {readBoards} from '../boards/model'
import {worksApi} from '../worksApi'
import type {SearchNavigationTarget as Target} from './navigation'
import type {PreparedLocation} from './prepareLocation'

const changed=()=>new Error('媒体来源、目标版本或可见范围已变化，请重新搜索。')
export async function prepareMedia(project:Project,target:Target,sourceDocument:string,checkText:(t:Target,f:Record<string,string>)=>void):Promise<PreparedLocation>{
  const {id,kind,context}=target
  const base={kind:'story' as const,documentId:sourceDocument,target}
  if(kind==='mapMarker'){
    const data=await mapNative.read(project.id)
    const map=data.maps.find(m=>m.id===context.mapId)
    const marker=data.markers.find(m=>m.id===id&&m.mapId===map?.id&&!m.archived)
    const layer=data.layers.find(l=>l.id===marker?.layerId&&l.mapId===map?.id&&l.visible)
    if(data.projectId!==project.id||!map||!marker||!layer||layer.id!==context.layerId||marker.revision!==target.revision||
       map.assetId!==context.assetId||map.assetVersionId!==context.assetVersionId)throw changed()
    checkText(target,{title:marker.name,description:marker.note})
    return {...base,tool:'maps',location:{kind,id,mapId:map.id,layerId:layer.id,documentId:sourceDocument},data:{maps:data}}
  }
  if(kind==='assetVersion'){
    const data=await readAssetLibrary(project.id)
    const asset=data.assets.find(a=>a.id===context.assetId)
    const version=data.versions.find(v=>v.id===id&&v.assetId===asset?.id)
    if(!asset||!version||version.version!==target.revision||id!==context.assetVersionId)throw changed()
    checkText(target,{title:asset.title,description:asset.description})
    return {...base,tool:'assets',location:{kind,id,assetId:asset.id,assetVersionId:id,documentId:sourceDocument},data:{assets:data}}
  }
  const current=project.works.find(w=>w.documentId===sourceDocument)
  const workId=context.workId??current?.id
  if(kind!=='boardCard'||!workId||!context.boardId)throw changed()
  const documentId=current?.id===workId?sourceDocument:(await worksApi.list(project.id)).find(w=>w.id===workId&&!w.archived)?.documentId
  if(!documentId||!project.works.some(w=>w.id===workId&&w.documentId===documentId))throw changed()
  const data=await readBoards(project.id,workId,context.boardId)
  const board=data.boards.find(b=>b.id===context.boardId&&b.workId===(context.workId??null))
  const card=board?.cards.find(c=>c.id===id)
  if(!board||!card||card.assetId!==(context.assetId??null)||card.versionId!==(context.assetVersionId??null)||card.nodeId!==(context.nodeId??null))throw changed()
  checkText(target,{title:card.display.title,description:card.display.description})
  return {...base,documentId,tool:'boards',location:{kind,id,boardId:board.id,documentId},data:{boards:data}}
}
