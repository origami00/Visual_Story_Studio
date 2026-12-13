import { createRoot } from 'react-dom/client'
import { AtlasWorkspace } from '../src/atlas/AtlasWorkspace'
import type { AtlasData, Edit, Recipe } from '../src/atlas/api'
import { picture } from './map-artwork'
import '../src/studio.css'

const projectId='atlas-fixture'
let state:AtlasData={
  projectId,snapshot:'atlas-start',maps:[{id:'map',name:'潮岬考察图',worldId:'harbor',assetId:'base',assetVersionId:'original'}],
  atlases:[],features:[],history:[],lore:[{id:'harbor',name:'旧港浮桥',archived:false}],
}
let serial=0,guard=false,canClose=0,submissions=0
function generated(recipe:Recipe){
  return Array.from({length:recipe.count},(_,i)=>{
    const x=.3+i*.2
    return {name:recipe.prefix+' '+(i+1),description:'',featureType:recipe.featureType,
      loreEntityId:null,vertices:[[x-.05,.46],[x+.06,.52],[x,.65]] as [number,number][]}
  })
}
function mutate(edit:Edit,commandId:string){
  const previousSnapshot=state.snapshot
  const next=structuredClone(state)
  let recordId='write-'+(++serial)
  next.snapshot='atlas-'+serial
  switch(edit.kind){
    case 'createAtlas':
      next.atlases.push({...next.maps.find(map=>map.id===edit.mapId)!,id:recordId,mapId:edit.mapId,name:edit.name})
      break
    case 'saveFeature':
      if(edit.featureId){
        recordId=edit.featureId
        next.features=next.features.map(f=>f.id===recordId?{...f,...edit.fields,revision:f.revision+1}:f)
      }else next.features.push({...edit.fields,id:recordId,atlasId:edit.atlasId,revision:1,archived:false,generationId:null})
      next.history.unshift({id:'version-'+serial,featureId:recordId,revision:next.features.find(f=>f.id===recordId)!.revision,
        fields:edit.fields,reason:'保存地理对象'})
      break
    case 'archiveFeature':
      recordId=edit.featureId
      next.features=next.features.map(f=>f.id===recordId?{...f,archived:edit.archived,revision:f.revision+1}:f)
      break
    case 'restoreVersion':{
      recordId=edit.featureId
      const prior=next.history.find(v=>v.id===edit.versionId)!
      next.features=next.features.map(f=>f.id===recordId?{...f,...prior.fields,revision:f.revision+1}:f)
      next.history.unshift({...prior,id:'version-'+serial,revision:next.features.find(f=>f.id===recordId)!.revision,reason:'从已核验版本恢复'})
      break
    }
    case 'confirmGeneration':
      next.features.push(...generated(edit.recipe).map((fields,i)=>({...fields,id:recordId+'-'+i,atlasId:edit.atlasId,
        revision:1,archived:false,generationId:recordId})))
      break
  }
  state=next
  return {data:next,receipt:{projectId,commandId,recordId,previousSnapshot,snapshot:next.snapshot}}
}
Object.assign(window,{
  atlasTest:()=>structuredClone({state,guard,canClose,submissions}),
  __TAURI_INTERNALS__:{
    invoke:async(command:string,args:Record<string,any>)=>{
      switch(command){
        case 'atlas_directory':return state
        case 'preview_asset_image':return {assetId:args.assetId,versionId:args.versionId,mimeType:'image/png',
          width:630,height:390,bytesBase64:picture(args.versionId)}
        case 'atlas_generate_preview':return {token:'fixture-token',candidates:generated(args.request.recipe)}
        case 'atlas_commit':
          if(args.request.snapshot!==state.snapshot)throw Error('REVISION_CONFLICT')
          submissions++
          return mutate(args.request.edit,args.request.commandId)
        default:throw Error('Unexpected test invoke '+command)
      }
    },
  },
})
createRoot(document.getElementById('root')!).render(<main className="studio" data-theme="dark">
  <AtlasWorkspace projectId={projectId} documentId="synthetic-doc" workId="synthetic-work"
    onClose={()=>{canClose++}} onDirtyChange={dirty=>{guard=dirty}}/>
</main>)
