import { invoke } from '@tauri-apps/api/core'
import type { TreeItem } from './tree'
import type { SceneFields } from '../scenes/types'

export interface SceneDetails {
  schema:'vss.scene.v1'; goal:string; conflict:string; outcome:string; time:string; place:string; progress:number
  clues:{id:string;text:string;targetId:string|null}[]
}
export type NativeSceneChange =
  | {kind:'edit';nodeId:string;revision:number;fields:SceneFields}
  | {kind:'addClue';nodeId:string;revision:number;text:string}
  | {kind:'resolveClue'|'reopenClue';nodeId:string;revision:number;clueId:string;targetId:string;targetRevision:number}

export interface NodeData { title:string; summary:string; notes:string; attributes:Record<string,string> }
export interface StoryNode extends TreeItem, NodeData {
  revision:number
  primaryVariantId:string|null
  archiveRootId:string|null
  status?:string
  scene?:SceneDetails
}
export interface Level { id:string; name:string; index:number; kind:'container'|'terminal'; allowChildren:boolean }
export interface Template { id:string; name:string; description:string; version:number; levels:Level[] }
export interface BodyLink {
  id:string; nodeId:string; documentId:string; chapterId:string; variantId:string; chapterTitle:string; chapterArchived:boolean
}
export interface StructureView {
  workId:string; revision:number; documentId:string; documentRevision:number
  selectedId:string|null; templateId:string|null; templates:Template[]; nodes:StoryNode[]; links:BodyLink[]
  history:{id:string;revision:number;name:string;nodeId:string|null;createdAt:number}[]
  linkVariants?: {id:string;nodeId:string;name:string;primary:boolean}[]
  sceneAvailable?:boolean
}
export type Action =
  | {kind:'scene';sceneLevelId:string;change:NativeSceneChange}
  | { kind:'createTemplate'; name:string; description:string; levels:string[] }
  | { kind:'selectTemplate'; templateId:string }
  | { kind:'create'; parentId:string|null; levelId:string; data:NodeData }
  | { kind:'update'; nodeId:string; data:NodeData }
  | { kind:'move'|'copy'; nodeId:string; parentId:string|null; index:number }
  | { kind:'archive'|'restore'; nodeId:string }
  | { kind:'link'; nodeId:string; documentId:string; chapterId:string; expectedDocumentRevision:number; variantId:string|null; createVariant:boolean }
  | { kind:'unlink'; linkId:string }

export const structures = {
  read: (projectId:string, workId:string, documentId:string) => invoke<StructureView>('structure_read',{projectId,workId,documentId}),
  edit: (projectId:string, workId:string, documentId:string, expectedRevision:number, commandId:string, action:Action) =>
    invoke<StructureView>('structure_edit',{projectId,request:{workId,documentId,expectedRevision,commandId,action}}),
  history: (projectId:string, workId:string, documentId:string, id:string) =>
    invoke<StructureView>('structure_history',{projectId,workId,documentId,id}),
}
