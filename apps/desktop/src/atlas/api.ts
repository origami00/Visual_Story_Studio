import { invoke } from '@tauri-apps/api/core'
import type { Geometry, ImageKey, Marker, Vertex } from '../maps/api'

export const featureNames = {
  continent:'大陆',island:'岛屿',shoreline:'海岸线',lake:'湖泊',river:'河流',road:'道路',terrain:'地形区',boundary:'边界线',
} as const
export type FeatureType = keyof typeof featureNames
export const featureTypeList = Object.keys(featureNames) as FeatureType[]
export function geometry(type:FeatureType):Geometry {
  return (type==='continent'||type==='island'||type==='lake'||type==='terrain')?'area':'line'
}
export interface Frame extends ImageKey {id:string;name:string;worldId:string|null}
export interface Atlas extends Frame {mapId:string}
export interface FeatureFields {
  name:string;description:string;featureType:FeatureType;vertices:Vertex[];loreEntityId:string|null
}
export interface Feature extends FeatureFields {id:string;atlasId:string;revision:number;archived:boolean;generationId:string|null}
export interface Version {id:string;featureId:string;revision:number;reason:string;fields:FeatureFields}
export interface TerrainContour {
  sourceFeatureId:string;sourceRevision:number;edgeM:number;peakM:number;seaLevelC:number|null;lapseCPerKm:number|null
}
export interface Recipe {
  seed:string;prefix:string;featureType:FeatureType;count:number;contour?:TerrainContour
}
export interface Generation {token:string;candidates:FeatureFields[]}
export interface AtlasData {
  projectId:string;snapshot:string;maps:Frame[];atlases:Atlas[];features:Feature[];history:Version[];
  lore:{id:string;name:string;archived:boolean}[]
}
export type Edit =
  | {kind:'createAtlas';mapId:string;name:string}
  | {kind:'saveFeature';atlasId:string;featureId:string|null;fields:FeatureFields}
  | {kind:'archiveFeature';atlasId:string;featureId:string;archived:boolean}
  | {kind:'restoreVersion';atlasId:string;featureId:string;versionId:string}
  | {kind:'confirmGeneration';atlasId:string;recipe:Recipe;token:string}
type Request={projectId:string;workId:string;snapshot:string;commandId:string;edit:Edit}
type Receipt={projectId:string;commandId:string;previousSnapshot:string;snapshot:string;recordId:string}
export const atlasNative = {
  read:(projectId:string)=>invoke<AtlasData>('atlas_directory',{projectId}),
  preview:(request:{projectId:string;snapshot:string;atlasId:string;recipe:Recipe})=>
    invoke<Generation>('atlas_generate_preview',{request}),
  commit:(documentId:string,request:Request)=>
    invoke<{receipt:Receipt;data:AtlasData}>('atlas_commit',{documentId,request}),
}
export function asMarker(fields:FeatureFields,id:string,atlasId:string,archived=false):Marker {
  return {id,mapId:atlasId,revision:1,archived,name:fields.name,note:fields.description,layerId:fields.featureType,
    loreEntityId:fields.loreEntityId,geometryKind:geometry(fields.featureType),vertices:fields.vertices}
}
export function measurements(fields:FeatureFields,width:number,height:number) {
  const points=fields.vertices
  let length=0
  let area=0
  const region=geometry(fields.featureType)==='area'
  const edges=region?points.length:Math.max(0,points.length-1)
  for(let i=0;i<edges;i++) {
    const [x,y]=points[i], [a,b]=points[(i+1)%points.length]
    length+=Math.hypot((x-a)*width,(y-b)*height)
    area+=x*b-y*a
  }
  return {length:width>0&&height>0?length:null,ratio:region?Math.abs(area)/2:null}
}
