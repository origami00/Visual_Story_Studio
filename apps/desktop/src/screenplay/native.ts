import { invoke } from '@tauri-apps/api/core'
import { creativeNative } from '../creativeRecovery'
import type { ScriptHost, ScriptSnapshot, SaveReceipt } from './session'
export const screenplayHost: ScriptHost = {
  stageDraft:request=>creativeNative.stage(request.projectId,{kind:'screenplay',workId:request.workId,documentId:request.documentId,expectedRevision:request.expectedRevision,lines:request.lines},request.commandId),
  clearDraft:identity=>creativeNative.clear(identity.projectId,'document',identity.documentId,identity.expectedRevision),
  save: request => invoke<SaveReceipt>('save_screenplay', { request }),
  checkReceipt: request => invoke<SaveReceipt | null>('check_screenplay_save', { request }),
}
export const openScreenplay = (projectId:string, documentId:string) =>
  invoke<ScriptSnapshot>('open_screenplay', {projectId,documentId})
export const createScreenplay = (projectId:string,workId:string,title:string,commandId:string) =>
  invoke<ScriptSnapshot>('create_screenplay', {projectId,workId,title,commandId})
export interface ScriptVersion {id:string;number:number;kind:string;snapshot:ScriptSnapshot}
export interface RestoreScript {projectId:string;workId:string;documentId:string;expectedRevision:number;versionId:string;commandId:string}
export const screenplayHistory=(projectId:string,workId:string,documentId:string)=>invoke<ScriptVersion[]>('screenplay_history',{projectId,workId,documentId})
export const restoreScreenplay=(request:RestoreScript)=>invoke<ScriptSnapshot>('restore_screenplay',{request})
