import { invoke } from '@tauri-apps/api/core'
import type { ComparePair } from './compare'
export interface Report{id:string;projectId:string;createdAt:number;schema:number;files:number;bytes:number;path:string;manifestSha256:string|null}
export interface Source{projectId:string;backupId:string;copyToken:string|null;contextHash:string}
export interface SourceEntry{report:Report;contextHash:string;eligible:boolean;diagnostic:string|null}
export interface Sources{projectId:string;title:string;entries:SourceEntry[];canActivate:false;diagnostic:string}
export type Target={kind:'novel'|'screenplay';workId:string;documentId:string}|{kind:'variant';workId:string;nodeId:string;variantId:string}
export interface State{target:Target;historyId:string|null}
export interface Selection{state:State;unitId:string}
export interface Entry{cursor:string;label:string;kind:string;archived:boolean;target:Target|null;diagnostic:string|null}
export interface Catalog{items:Entry[];nextAfter:string|null;retainedDocuments:number;retainedVariants:number}
export interface Unit{id:string;label:string;archived:boolean}
export interface Units{items:Unit[];nextAfter:string|null}
export interface Version{id:string;number:number;kind:string;label:string;nextUnitId:string|null}
export interface Versions{items:Version[];nextBefore:number|null}
export interface TextPage{title:string;text:string;sha256:string;bytes:number;utf16Units:number;start:number;end:number;nextStart:number|null}
export interface Overview{report:Report;contextHash:string;readOnly:true;canActivate:false;diagnostic:string;content:Catalog}
export type MediaTarget = { kind: 'version'; assetId: string; versionId: string } | { kind: 'inventory'; assetId: string }
export interface MediaSelection { target: MediaTarget; expectedSha256: string }
export interface MediaEntry {
  cursor: string
  target: MediaTarget
  title: string
  sourceName: string
  version: number | null
  mimeType: string
  size: number
  sha256: string
  recordedStatus: 'available' | 'missing' | 'hash_mismatch' | 'unverified'
  canPreview: boolean
}
export interface MediaCatalog { items: MediaEntry[]; nextAfter: string | null }
export interface MediaImage {
  target: MediaTarget
  sha256: string
  mimeType: string
  width: number
  height: number
  bytesBase64: string
}
export type Read={kind:'catalog';after:string|null}|{kind:'units';state:State;after:string|null}|{kind:'versions';target:Target;before:number|null}|{kind:'text';selection:Selection;start:number}
  | { kind: 'media'; after: string | null } | { kind: 'image'; selection: MediaSelection } | { kind: 'compare'; pair: ComparePair }
export const recoveryCopyApi={
 sources:(projectId:string)=>invoke<Sources>('recovery_copy_sources',{projectId}),
 choose:(source:Source)=>invoke<{token:string;path:string}|null>('recovery_copy_choose',{source}),
 inspect:(source:Source,jobId:string=crypto.randomUUID())=>invoke<Overview>('recovery_copy_inspect',{source,jobId}),
 read:<T>(source:Source,request:Read,jobId:string=crypto.randomUUID())=>invoke<T>('recovery_copy_read',{source,request,jobId}),
 export:(source:Source,selection:Selection,expectedSha256:string,jobId:string=crypto.randomUUID())=>invoke<string|null>('recovery_copy_export',{source,selection,expectedSha256,jobId}),
 cancel:(jobId:string)=>invoke<boolean>('backup_cancel',{jobId}),
 release:(token:string)=>invoke<void>('backup_release',{token}),
}
export function validPage(page:TextPage,start:number){
 if(!Number.isSafeInteger(start)||start<0||page.start!==start||!Number.isSafeInteger(page.end)||page.end<start||page.end-start!==page.text.length||page.end>page.utf16Units||!Number.isSafeInteger(page.utf16Units)||page.utf16Units<0||!Number.isSafeInteger(page.bytes)||page.bytes<0||page.bytes<new TextEncoder().encode(page.text).length||!/^[a-f0-9]{64}$/.test(page.sha256)||/[\ud800-\udfff]/u.test(page.text)||(page.nextStart!==null&&page.nextStart!==page.end)||((page.nextStart===null)!==(page.end===page.utf16Units))||(page.end===start&&start<page.utf16Units))throw Error('RECOVERY_COPY_INVALID')
 return page
}

const id = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u
const digest = /^[a-f0-9]{64}$/u
const mimes = ['image/png', 'image/jpeg', 'image/gif', 'image/webp']
const maxImage = 8 * 1024 * 1024
const label = (text: unknown, max: number) => typeof text === 'string' && text.length <= max && !!text.trim()
const targetId = (target: MediaTarget) => target?.kind === 'version' && id.test(target.assetId) && id.test(target.versionId)
  ? target.versionId : target?.kind === 'inventory' && id.test(target.assetId) ? target.assetId : null

export function validMediaPage(page: MediaCatalog, after: string | null) {
  if (!page || !Array.isArray(page.items) || page.items.length > 64) throw Error('RECOVERY_COPY_INVALID')
  let previous = after
  for (const item of page.items) {
    if (!item || typeof item.cursor !== 'string' || item.cursor !== targetId(item.target) || (previous !== null && item.cursor <= previous) ||
      !label(item.title, 512) || !label(item.sourceName, 512) || !label(item.mimeType, 256) ||
      !Number.isSafeInteger(item.size) || item.size < 0 || typeof item.sha256 !== 'string' || !digest.test(item.sha256) ||
      !['available', 'missing', 'hash_mismatch', 'unverified'].includes(item.recordedStatus) ||
      typeof item.canPreview !== 'boolean' || (item.canPreview && (!mimes.includes(item.mimeType) || item.size < 1 || item.size > maxImage)) ||
      (item.target.kind === 'version' ? !Number.isSafeInteger(item.version) || (item.version ?? 0) < 1 : item.version !== null))
      throw Error('RECOVERY_COPY_INVALID')
    previous = item.cursor
  }
  if (page.nextAfter !== null && (page.items.length !== 64 || page.nextAfter !== previous)) throw Error('RECOVERY_COPY_INVALID')
  return page
}

export function imageSource(image: MediaImage, entry: MediaEntry) {
  const sized = (n: number) => Number.isInteger(n) && n > 0 && n <= 8192
  if (!image || !image.target || !entry.canPreview || targetId(image.target) !== entry.cursor || image.target.kind !== entry.target.kind ||
    image.target.assetId !== entry.target.assetId || image.sha256 !== entry.sha256 || image.mimeType !== entry.mimeType ||
    !mimes.includes(image.mimeType) || !sized(image.width) || !sized(image.height) || image.width * image.height > 24_000_000 ||
    typeof image.bytesBase64 !== 'string' || image.bytesBase64.length !== Math.ceil(entry.size / 3) * 4 ||
    !/^[A-Za-z0-9+/]+={0,2}$/u.test(image.bytesBase64))
    throw Error('RECOVERY_COPY_INVALID')
  const padding = image.bytesBase64.length - image.bytesBase64.replace(/=+$/u, '').length
  if (image.bytesBase64.length / 4 * 3 - padding !== entry.size) throw Error('RECOVERY_COPY_INVALID')
  return `data:${image.mimeType};base64,${image.bytesBase64}`
}

export const mediaErrors: Record<string, string> = {
  RECOVERY_MEDIA_MISSING: '保全清单中的素材文件缺失。请保留此目录，改选完整副本后重新核验。',
  RECOVERY_MEDIA_MISMATCH: '保全副本的素材文件与登记的指纹不符。请保留此目录，改选完整副本后重新核验。',
  RECOVERY_MEDIA_UNSUPPORTED: '此图片无法安全预览。文件仍保留在完整副本中。',
}
