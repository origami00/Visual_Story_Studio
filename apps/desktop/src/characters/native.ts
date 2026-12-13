import { invoke } from '@tauri-apps/api/core'
import type { CharacterCommand, CharacterData, CharacterReceipt } from './types'

export const castNative = {
  load: (projectId: string) => invoke<CharacterData>('character_directory', { projectId }),
  commit: (documentId: string, request: CharacterCommand) =>
    invoke<{ receipt: CharacterReceipt; data: CharacterData }>('character_commit', { documentId, request }),
}

export const loadPersonalContext=(projectId:string,characterId:string)=>
  invoke<import('./context').PersonalContext>('read_character_context',{projectId,characterId})
