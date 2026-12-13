import { invoke } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'
import { readAssetImage, type AssetPreview } from '../assets/api'

export type Vertex = [number, number]
export type Geometry = 'point' | 'line' | 'area'
export const geometryNames = { point: '点', line: '路线', area: '区域' } as const
export interface ImageKey { assetId: string; assetVersionId: string }
export interface MapFields { name: string; description: string; worldId: string | null; loreEntityId: string | null }
export interface ImageMap extends MapFields, ImageKey { id: string; revision: number }
export interface Layer { id: string; mapId: string; order: number; name: string; visible: boolean; revision: number }
export interface MarkFields {
  name: string; note: string; layerId: string; loreEntityId: string | null
  geometryKind: Geometry; vertices: Vertex[]
}
export interface Marker extends MarkFields { id: string; mapId: string; archived: boolean; revision: number }
export interface Choice { id: string; name: string; worldId: string | null; archived: boolean }
export type MarkerTarget='storyNode'|'storyEvent'|'character'
export interface LinkTarget {targetType:MarkerTarget; targetId:string; targetRevision:number; usageRole:string}
export interface MarkerLink extends LinkTarget {
  id:string; mapId:string; markerId:string; targetTitle:string|null; currentRevision:number|null
}
export interface MapData {
  storyLinks?: MarkerLink[]
  projectId: string; snapshot: string; maps: ImageMap[]; layers: Layer[]; markers: Marker[]
  worlds: Choice[]; lore: Choice[]
}
export type Calibration = {kind:'keep'} | {kind:'anchors'; old:[Vertex,Vertex,Vertex]; new:[Vertex,Vertex,Vertex]}
export type MapEdit =
  | { kind: 'createMap'; fields: MapFields; image: ImageKey }
  | { kind: 'editMap'; mapId: string; fields: MapFields }
  | { kind: 'saveLayer'; mapId: string; layerId: string | null; name: string; visible: boolean }
  | { kind: 'orderLayers'; mapId: string; layerIds: string[] }
  | { kind: 'saveMarker'; mapId: string; markerId: string | null; fields: MarkFields }
  | { kind: 'linkMarker'; mapId:string; markerId:string; target:LinkTarget }
  | { kind: 'unlinkMarker'; mapId:string; markerId:string; linkId:string }
  | { kind: 'archiveMarker'; mapId: string; markerId: string; archived: boolean }
  | { kind: 'replaceImage'; mapId: string; image: ImageKey; calibration: Calibration }
interface Receipt { projectId: string; commandId: string; previousSnapshot: string; snapshot: string; recordId: string }

export const mapNative = {
  read: (projectId: string) => invoke<MapData>('image_map_directory', { projectId }),
  commit: (documentId: string, request: {projectId:string; workId:string; commandId:string; snapshot:string; edit:MapEdit}) =>
    invoke<{data:MapData; receipt:Receipt}>('image_map_commit', { documentId, request }),
  preview: (request: {projectId:string; snapshot:string; mapId:string; image:ImageKey; calibration:Calibration}) =>
    invoke<Marker[]>('image_map_preview', { request }),
}

export function useMapImage(projectId: string, key?: ImageKey) {
  const id = key?.assetId, version = key?.assetVersionId
  const [result, setResult] = useState<{projectId:string; id:string; version:string; retry:number; image?:AssetPreview; error?:boolean}>()
  const [retry, setRetry] = useState(0)
  useEffect(() => {
    if (!id || !version) return
    let active = true
    setResult(undefined)
    const session = {projectId,id,version,retry}
    readAssetImage(projectId,id,version).then(async image => {
      if (!active) return
      // Container checks alone cannot establish that the raster can be drawn.
      // Never enable creation or replacement before the actual decoder agrees.
      const raster = new Image()
      raster.src = image.src
      await raster.decode()
      const {naturalWidth:width,naturalHeight:height} = raster
      const upright = width===image.width && height===image.height
      const rotated = image.mimeType==='image/jpeg' && width===image.height && height===image.width
      if (!upright && !rotated) throw Error('ASSET_DIMENSIONS_INVALID')
      if (active) setResult({...session,image:{...image,width,height}})
    }).catch(() => { if (active) setResult({...session,error:true}) })
    return () => { active = false }
  }, [projectId,id,version,retry])
  const matching = result?.projectId===projectId && result.id===id && result.version===version && result.retry===retry ? result : undefined
  return { image:matching?.image, error:!!matching?.error, retry:()=>setRetry(attempt=>attempt+1) }
}

export function mapFailure(error: unknown) {
  const value = error instanceof Error ? error.message : String(error)
  switch (value) {
    case 'REVISION_CONFLICT': return '地图资料已更新。输入已保留，请读取新版本后核对。'
    case 'PROJECT_BUSY': return '项目正被占用，请稍后重试。'
    case 'MIGRATION_COMMIT_UNKNOWN': return '保存结果还未确认。保持输入重试可核对原命令。'
    case 'TARGET_NOT_FOUND': return '地图、图层或设定已不可用。'
    case 'COMMAND_PERMISSION_DENIED': return '无法确认当前文稿、作品与项目的归属。'
    case 'COMMAND_INVALID': return '请核对名称、图层与标注坐标。区域边界应闭合且无交叉。'
    default: return /[\u3400-\u9fff]/u.test(value) ? value : '无法读取或保存地图，请重试。'
  }
}
