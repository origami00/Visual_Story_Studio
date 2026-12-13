import type { AssetEntry, AssetReference, Availability } from './api'
import type { IconName } from '../Icons'

export const typeNames: Record<string,string> = {image:'图片',video:'视频',audio:'音频',attachment:'附件'}
export const statusNames: Record<Availability,string> = {
  available:'可用', missing:'文件缺失', hash_mismatch:'内容不匹配', unverified:'待核验',
}
export const targetNames: Record<AssetReference['targetType'],string> = {work:'作品',document:'文档',storyNode:'故事节点',storyEvent:'故事事件',character:'人物',loreEntity:'设定',boardItem:'分镜卡片'}
export function typeName(asset:AssetEntry) {
  return Object.hasOwn(typeNames,asset.assetType) ? typeNames[asset.assetType] : '附件'
}
export function assetIcon(asset:AssetEntry): IconName {
  if (asset.assetType === 'image') return 'image'
  if (asset.assetType === 'video') return 'film'
  return 'file'
}
export function sizeLabel(bytes:number) {
  if (bytes < 1024) return bytes + ' B'
  const unit = bytes < 1024 ** 2 ? 'KiB' : bytes < 1024 ** 3 ? 'MiB' : 'GiB'
  const divisor = unit === 'KiB' ? 1024 : unit === 'MiB' ? 1024 ** 2 : 1024 ** 3
  return (bytes / divisor).toLocaleString('zh-CN',{maximumFractionDigits:1}) + ' ' + unit
}
export function importDate(ms:number) {
  const date = new Date(ms)
  return Number.isNaN(date.getTime()) ? '时间未知' : date.toLocaleString('zh-CN', {hour12:false})
}
