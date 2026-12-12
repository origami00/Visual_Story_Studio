import { invoke } from '@tauri-apps/api/core'
import type { TreeItem } from './tree'

export interface NodeData { title:string; summary:string; notes:string; attributes:Record<string,string> }
export interface StoryNode extends TreeItem, NodeData {
  revision:number
  primaryVariantId:string|null
  archiveRootId:string|null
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
}
export type Action =
  | { kind:'createTemplate'; name:string; description:string; levels:string[] }
  | { kind:'selectTemplate'; templateId:string }
  | { kind:'create'; parentId:string|null; levelId:string; data:NodeData }
  | { kind:'update'; nodeId:string; data:NodeData }
  | { kind:'move'|'copy'; nodeId:string; parentId:string|null; index:number }
  | { kind:'archive'|'restore'; nodeId:string }
  | { kind:'link'; nodeId:string; documentId:string; chapterId:string; expectedDocumentRevision:number; variantId:string|null; createVariant:boolean }
  | { kind:'unlink'; linkId:string }

export const structures = {
  read: (projectId:string, workId:string) => invoke<StructureView>('structure_read',{projectId,workId}),
  edit: (projectId:string, workId:string, expectedRevision:number, commandId:string, action:Action) =>
    invoke<StructureView>('structure_edit',{projectId,request:{workId,expectedRevision,commandId,action}}),
  history: (projectId:string, workId:string, id:string) => invoke<StructureView>('structure_history',{projectId,workId,id}),
}
