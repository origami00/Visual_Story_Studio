import { invoke } from '@tauri-apps/api/core'

export interface AssetPreview {
  assetId: string
  versionId: string
  mimeType: string
  width: number
  height: number
  src: string
}
export interface ImagePayload {
  assetId: string
  versionId: string
  mimeType: string
  width: number
  height: number
  bytesBase64: string
}

export const imageFormats = ['image/png','image/jpeg','image/gif','image/webp']
export function rasterSource(payload: ImagePayload, assetId: string, versionId?: string | null): AssetPreview {
  const {mimeType, bytesBase64} = payload
  if (payload.assetId !== assetId || !payload.versionId || (versionId != null && versionId !== payload.versionId) ||
    !Number.isSafeInteger(payload.width) || payload.width < 1 || !Number.isSafeInteger(payload.height) || payload.height < 1 ||
    !imageFormats.includes(mimeType) || typeof bytesBase64 !== 'string' || bytesBase64.length < 4) {
    throw Error('ASSET_PREVIEW_INVALID')
  }
  let head: string
  try { head = atob(bytesBase64.slice(0,24)) }
  catch { throw Error('ASSET_PREVIEW_INVALID') }
  const valid = mimeType === 'image/png' ? head.startsWith('\x89PNG\r\n\x1a\n') :
    mimeType === 'image/jpeg' ? head.startsWith('\xff\xd8\xff') :
    mimeType === 'image/gif' ? head.startsWith('GIF87a') || head.startsWith('GIF89a') :
    head.startsWith('RIFF') && head.slice(8,12) === 'WEBP'
  if (!valid) throw Error('ASSET_PREVIEW_INVALID')
  return {assetId, versionId:payload.versionId, width:payload.width, height:payload.height, mimeType, src:'data:' + mimeType + ';base64,' + bytesBase64}
}

// The native service verifies the selected project's file, integrity, version and dimensions.
export async function readAssetImage(projectId: string, assetId: string, versionId: string | null = null) {
  const payload = await invoke<ImagePayload>('preview_asset_image', {projectId,assetId,versionId})
  return rasterSource(payload,assetId,versionId)
}
