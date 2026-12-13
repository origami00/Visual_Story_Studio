import { invoke } from '@tauri-apps/api/core'
import type { ScriptHost, ScriptSnapshot, SaveReceipt } from './session'
export const screenplayHost: ScriptHost = {
  save: request => invoke<SaveReceipt>('save_screenplay', { request }),
  checkReceipt: request => invoke<SaveReceipt | null>('check_screenplay_save', { request }),
}
export const openScreenplay = (projectId:string, documentId:string) =>
  invoke<ScriptSnapshot>('open_screenplay', {projectId,documentId})
export const createScreenplay = (projectId:string,workId:string,title:string,commandId:string) =>
  invoke<ScriptSnapshot>('create_screenplay', {projectId,workId,title,commandId})
