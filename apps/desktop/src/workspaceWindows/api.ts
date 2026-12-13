import type { Resume } from './transfer'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'

export type Role = 'reference' | 'navigator'
export type Target = {workId:string;documentId:string;chapterId:string}
export type Placement = {preferOther:boolean;x:number;y:number;width:number;height:number}
export type Spec = {role:Role;target:Target;placement?:Placement}
type WorkInfo = {id:string;title:string;documentId:string;documentTitle:string;chapters:{id:string;title:string}[]}
export type Pane = {
  delivery?:string
  resume?:Resume
  projectTitle:string;role:Role;light:boolean;target:Target;works:WorkInfo[]
  chapterTitle:string;workTitle:string;documentTitle:string;documentRevision:number;text:string
}
export type Locate = {projectId:string;target:Target;requestId:string;slot:string}
export const roles: Record<Role,string> = {reference:'独立对照',navigator:'章节定位'}

export function isAuxiliaryWindow() {
  try { return getCurrentWindow().label.startsWith('vss-workspace-') }
  catch { return false }
}

export const windowsApi = {
  open: (projectId:string,specs:Spec[],replace:boolean,light:boolean,resume?:Resume) =>
    invoke<void>('workspace_open_slots',{request:{projectId,specs,replace,light,...(resume?{resume}:{})}}),
  list: (projectId:string) => invoke<Spec[]>('workspace_list_slots',{projectId}),
  reveal: (projectId:string) => invoke<void>('workspace_reveal_slots',{projectId}),
  ready: (delivery:string,target:Target,revision:number) =>
    invoke<void>('workspace_slot_ready',{delivery,target,revision}),
  read: () => invoke<Pane>('workspace_read_slot'),
  status: (requestId:string|null) => invoke<boolean|null>('workspace_slot_status',{requestId}),
  select: (target:Target) => invoke<Pane>('workspace_select_target',{target}),
  locate: (requestId:string) => invoke<void>('workspace_locate_main',{requestId}),
  validateLocate: (request:Locate) => invoke<boolean>('workspace_validate_locate',{request}),
  located: ({slot,requestId}:Locate,accepted:boolean) =>
    invoke<void>('workspace_locate_result',{slot,requestId,accepted}),
  close: () => invoke<void>('workspace_close_slot'),
}
