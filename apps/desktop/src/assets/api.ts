import { invoke } from '@tauri-apps/api/core'

export { readAssetImage } from './preview'
export type { AssetPreview } from './preview'

export type Availability = 'available' | 'missing' | 'hash_mismatch' | 'unverified'
export interface AssetEntry {
  id: string
  title: string
  fileName: string
  description: string
  assetType: string
  mimeType: string
  fileSize: number
  availability: Availability
  sha256: string
  version: number
  createdAt: number
}
export interface AssetVersion {
  id: string
  assetId: string
  version: number
  sourceName: string
  mimeType: string
  fileSize: number
  sha256: string
  availability: Availability
  width: number | null
  height: number | null
  current: boolean
  createdAt: number
}
export type StoryTargetKind = 'storyNode'|'storyEvent'|'character'|'loreEntity'|'boardItem'
export interface StoryTarget {id:string;title:string;revision:number}
export function searchAssetTargets(request:{projectId:string;documentId:string;targetType:StoryTargetKind;query:string;afterId?:string}){
  return invoke<{items:StoryTarget[];nextAfterId:string|null}>('asset_link_targets',{request})
}
export interface AssetTarget {
  id: string
  title: string
  targetType: 'work' | 'document'
}
export interface AssetReference {
  id: string
  assetId: string
  targetType: AssetTarget['targetType']|StoryTargetKind
  versionId?:string|null
  targetRevision?:number|null
  targetTitle?:string|null
  currentRevision?:number|null
  targetId: string
  usageRole: string
}
export interface AssetLibrary {
  revision: number
  assets: AssetEntry[]
  versions: AssetVersion[]
  references: AssetReference[]
  targets: AssetTarget[]
}
export interface AssetFileChoice {
  token: string
  name: string
  size: number
}
interface CommandContext {
  projectId: string
  documentId: string
  expectedRevision: number
  commandId: string
}
export interface AssetImportRequest extends CommandContext {
  token: string
  assetId?: string | null
}
export interface AssetRestoreRequest extends CommandContext {
  token: string
  assetId: string
  versionId: string
}
export interface ImportedAssets extends AssetLibrary {
  selectedAssetId: string
  selectedVersionId: string
}
export type AssetAction =
  | {kind:'updateAsset'; id:string; title:string; description:string}
  | {kind:'verifyAsset'; id:string; versionId?:string|null}
  | {kind:'addReference'; reference:AssetReference}
  | {kind:'removeReference'; id:string}
export interface AssetMutation extends CommandContext { action: AssetAction }
export interface AssetWorkspaceProps {
  projectId: string
  documentId: string
  workId: string
  onClose: () => void
  onDirtyChange?: (dirty:boolean) => void
}
export const readAssetLibrary = (projectId: string) =>
  invoke<AssetLibrary>('read_asset_library', {projectId})
export const pickAssetFile = (projectId: string) =>
  invoke<AssetFileChoice|null>('pick_asset_file', {projectId})
export const releaseAssetFile = (token: string) =>
  invoke<void>('release_asset_file', {token})
export const importAsset = (request: AssetImportRequest) =>
  invoke<ImportedAssets>('import_asset', {request})
export const restoreAssetFile = (request: AssetRestoreRequest) =>
  invoke<ImportedAssets>('restore_asset_file', {request})
export const mutateAssetLibrary = (request: AssetMutation) =>
  invoke<AssetLibrary>('mutate_asset_library', {request})

export interface RecoveryCandidate { key:string; size:number; mimeType:string; sha256:string }
export interface RecoveryList { candidates:RecoveryCandidate[]; rejected:number }
export const listAssetRecovery = (projectId:string) =>
  invoke<RecoveryList>('list_asset_recovery_candidates',{projectId})
export const selectAssetRecovery = (projectId:string,key:string) =>
  invoke<AssetFileChoice>('select_asset_recovery_candidate',{projectId,key})

export interface AttachmentCopyRequest {
  projectId:string
  assetId:string
  versionId:string
  libraryRevision:number
}
export interface AttachmentCopyReceipt {
  assetId:string
  versionId:string
  fileName:string
  sha256:string
}
export const copyAssetAttachment = (request:AttachmentCopyRequest) =>
  invoke<AttachmentCopyReceipt|null>('copy_asset_attachment',{request})
