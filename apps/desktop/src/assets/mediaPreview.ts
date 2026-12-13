import {invoke} from '@tauri-apps/api/core'

export type PlaybackMime = 'audio/wav' | 'video/webm'
export const playbackFormats = new Set<string>(['audio/wav','video/webm'])
export const playbackLimit = 8 * 1024 * 1024

export type MediaBinding = {
  projectId:string
  assetId:string
  versionId:string
  libraryRevision:number
  mimeType:PlaybackMime
  sha256:string
  fileSize:number
}
type Reply = Omit<MediaBinding,'fileSize'> & {
  durationMs:number
  width:number|null
  height:number|null
  bytesBase64:string
}
export type Playback = {bytes:Blob; duration:number; width:number|null; height:number|null}
let inFlight = false

export async function readAssetPlayback(binding:MediaBinding):Promise<Playback> {
  if (inFlight) throw new Error('ASSET_PLAYBACK_BUSY')
  const {projectId,assetId,versionId,libraryRevision,mimeType,sha256,fileSize} = binding
  inFlight = true
  try {
    const result = await invoke<Reply>('preview_asset_playback', {request:{projectId,assetId,versionId,libraryRevision}})
    if (result.projectId !== projectId || result.assetId !== assetId || result.versionId !== versionId ||
      result.libraryRevision !== libraryRevision || result.mimeType !== mimeType || !playbackFormats.has(result.mimeType) ||
      result.sha256 !== sha256 || !Number.isSafeInteger(fileSize) || fileSize<1 || fileSize>playbackLimit ||
      typeof result.bytesBase64 !== 'string' || result.bytesBase64.length!==4 * Math.ceil(fileSize/3) ||
      !Number.isSafeInteger(result.durationMs) || result.durationMs<1 || result.durationMs>300000) {
      throw new Error('ASSET_FILE_CHANGED')
    }
    const dimensions = result.width!==null && Number.isInteger(result.width) && result.width>0 && result.width<=1920 &&
      result.height!==null && Number.isInteger(result.height) && result.height>0 && result.height<=1080
    if (mimeType==='video/webm' ? !dimensions : result.width!==null || result.height!==null) {
      throw new Error('ASSET_PREVIEW_UNSUPPORTED')
    }
    const source = atob(result.bytesBase64)
    if (source.length!==fileSize) throw new Error('ASSET_FILE_CHANGED')
    const buffer = new Uint8Array(fileSize)
    for (let index=0; index<fileSize; index++) buffer[index]=source.charCodeAt(index)
    return {bytes:new Blob([buffer],{type:mimeType}),duration:result.durationMs/1000,width:result.width,height:result.height}
  } finally {
    inFlight = false
  }
}

export function playbackError(error:unknown):string {
  const message = error instanceof Error ? error.message : typeof error==='string' ? error : ''
  switch (message) {
    case 'ASSET_FILE_CHANGED':
    case 'ASSET_FILE_MISSING':
    case 'REVISION_CONFLICT': return '这个文件或版本已变化，请刷新资产列表后重试。'
    case 'ASSET_PLAYBACK_BUSY': return '正在校验上一个预览，请稍后重试。'
    case 'ASSET_PREVIEW_UNSUPPORTED': return '文件超出预览限制，或音视频编码不受支持。'
    default: return '无法加载此版本的本地预览。'
  }
}
