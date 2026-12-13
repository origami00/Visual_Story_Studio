import {Fragment} from 'react'
import type {SearchNavigationTarget as Target} from './navigation'

export function mediaTitle(target:Target,title:string){
  return target.kind==='assetVersion'?title+' · v'+target.revision:title
}
export function MediaIdentity({target}:{target:Target}){
  const c=target.context
  if(target.kind!=='mapMarker'&&target.kind!=='assetVersion'&&target.kind!=='boardCard')return null
  const rows=target.kind==='mapMarker'?[['地图',c.mapId],['图层',c.layerId],['标记',target.id],['底图版本',c.assetVersionId]]:
    target.kind==='boardCard'?[['故事板',c.boardId],['卡片',target.id],['故事板版本',String(target.revision)]]:
    [['素材',c.assetId],['固定版本',target.id],['版本号',String(target.revision)]]
  return <details className="search-work-relation"><summary>查看媒体定位标识</summary><dl>
    {rows.map(([label,id])=>id&&<Fragment key={label}><dt>{label}</dt><dd>{id}</dd></Fragment>)}
  </dl></details>
}
