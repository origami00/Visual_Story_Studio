import { invoke } from '@tauri-apps/api/core'
import type {BoardWorkspaceProps} from '../boards/model'

export type ProductionStatus='draft'|'planned'|'filmed'|'approved'
export const statusLabels:Record<ProductionStatus,string>={draft:'草稿',planned:'待拍摄',filmed:'已拍摄',approved:'已验收'}
export interface Brief {shotSize:string;cameraAngle:string;movement:string;lens:string;visual:string;dialogue:string;sound:string;notes:string}
export interface Pin {assetId:string;versionId:string;usageRole:string}
export interface Shot {id:string;title:string;sourceType:'original'|'node'|'board';nodeId:string|null;sourceBoardId:string|null;sourceItemId:string|null
  durationMs:number|null;productionStatus:ProductionStatus;brief:Brief;pins:Pin[]}
export interface Source {active:boolean;boardId:string;boardTitle:string;boardType:'storyboard'|'moodboard';boardRevision:number;itemId:string;title:string;description:string;nodeId:string|null;assetId:string|null;versionId:string|null;fingerprint:string}
export interface Version {assetId:string;versionId:string;title:string;version:number;mimeType:string;availability:string}
export interface ReviewEvidence {shotId:string;pin:Pin;applies:boolean}
export interface ShotGraph {revision:number;workTitle:string;shots:Shot[];nodes:{id:string;title:string}[];sources:Source[];assets:Version[];reviewEvidence?:ReviewEvidence[]}
export interface ShotWorkspaceProps extends Pick<BoardWorkspaceProps,'projectId'|'workId'|'documentId'|'onClose'|'onDirtyChange'> {initialBoardId?:string;initialCardId?:string}
export type Action={kind:'putShot';shot:Shot}|{kind:'removeShot';id:string}|{kind:'moveShot';id:string;beforeId:string|null}
  |{kind:'reviewShot';id:string;productionStatus:'approved'|'filmed';pin:Pin|null}
  |{kind:'adoptShotSource';id:string;sourceFingerprint:string;selection:SourceSelection}
  |{kind:'assembleBoardShots';boardId:string;boardRevision:number;cards:BoardShotPick[]}
export interface BoardShotPick {cardId:string;sourceFingerprint:string;shotId:string;allowDuplicate:boolean}
export interface SourceSelection {title:boolean;visual:boolean;image:boolean}
export interface ShotRequest {projectId:string;documentId:string;workId:string;commandId:string;expectedRevision:number;action:Action}
export const readShots=(projectId:string,workId:string)=>invoke<ShotGraph>('read_shot_list',{projectId,workId})
export const mutateShots=(request:ShotRequest)=>invoke<ShotGraph>('mutate_shot_list',{request})
export function newShot():Shot {
  return {id:crypto.randomUUID(),title:'',sourceType:'original',nodeId:null,sourceBoardId:null,sourceItemId:null,durationMs:null,
    productionStatus:'draft',brief:{shotSize:'',cameraAngle:'',movement:'',lens:'',visual:'',dialogue:'',sound:'',notes:''},pins:[]}
}
export function sourceVersion(source:Source,assets:Version[]):Version|undefined {
  return assets.find(asset=>asset.assetId===source.assetId && asset.versionId===source.versionId)
}
export function fromSource(source:Source,assets:Version[]):Shot {
  const shot=newShot()
  const image=sourceVersion(source,assets)
  return {...shot,title:source.title,sourceType:'board',sourceBoardId:source.boardId,sourceItemId:source.itemId,nodeId:source.nodeId,
    brief:{...shot.brief,visual:source.description},pins:image?.availability==='available'
      ?[{assetId:image.assetId,versionId:image.versionId,usageRole:'画面参考'}]:[]}
}
export function durationText(ms:number|null):string {
  if(ms===null)return ''
  const n=BigInt(ms), fraction=String(n%1000n).padStart(3,'0').replace(/0+$/,'')
  return String(n/1000n)+(fraction?'.'+fraction:'')
}
/** Keep decimal author input intact until save. Invalid precision is never rounded. */
export function parseDuration(value:string):number|null|undefined {
  if(!value.trim())return null
  if(!/^\d+(?:\.\d{1,3})?$/.test(value.trim()))return undefined
  const [seconds,fraction='']=value.trim().split('.')
  const significant=seconds.replace(/^0+/,'')
  if(significant.length>13)return undefined
  const ms=BigInt(significant||'0')*1000n+BigInt(fraction.padEnd(3,'0'))
  return ms>0n && ms<=BigInt(Number.MAX_SAFE_INTEGER)?Number(ms):undefined
}
export function timecode(ms:bigint|null) {
  if(ms===null)return '待定'
  const pad=(n:bigint,size=2)=>String(n).padStart(size,'0')
  return pad(ms/3600000n)+':'+pad(ms/60000n%60n)+':'+pad(ms/1000n%60n)+'.'+pad(ms%1000n,3)
}
export function schedule(shots:Shot[]) {
  let start:bigint|null=0n
  return shots.map(s=>{
    const end:bigint|null=start===null || s.durationMs===null?null:start+BigInt(s.durationMs)
    const entry={shot:s,start,end};start=end;return entry
  })
}
export function issues(shot:Shot,duration:number|null|undefined):string[] {
  const errors=[]
  if(!shot.title.trim())errors.push('请填写镜头名称。')
  if(duration===undefined)errors.push('时长应为正数，最多三位小数。')
  if(shot.sourceType==='node' && !shot.nodeId)errors.push('请选择作品节点。')
  if(shot.sourceType==='board' && !shot.sourceItemId)errors.push('请选择来源分镜。')
  if(shot.productionStatus!=='draft' && (!shot.brief.visual.trim() || duration==null))errors.push('进入制作前需填写画面内容和预计时长。')
  return errors
}
export function sourceName(graph:ShotGraph,s:Shot) {
  if(s.sourceType==='original')return '原创建镜'
  if(s.sourceType==='node')return graph.nodes.find(n=>n.id===s.nodeId)?.title??'已停用的作品节点'
  const origin=graph.sources.find(c=>c.itemId===s.sourceItemId && c.boardId===s.sourceBoardId)
  return origin?origin.boardTitle+' / '+origin.title+(origin.active?'':'（已停用）'):'已停用的分镜卡片'
}
export function reviewEvidenceLabel(graph:ShotGraph,shot:Shot) {
  if(shot.productionStatus!=='approved')return ''
  const record=graph.reviewEvidence?.find(item=>item.shotId===shot.id)
  if(!record)return '暂无固定素材验收记录'
  if(!record.applies)return '固定素材验收记录需复核'
  const version=graph.assets.find(item=>item.assetId===record.pin.assetId && item.versionId===record.pin.versionId)
  return '固定素材验收记录 · '+(version ? version.title+' · v'+version.version : '原版本不可用')
}
export function delivery(graph:ShotGraph):string {
  const lines=[graph.workTitle+' · 镜头交付单','作品镜头表版本 '+graph.revision+' · '+graph.shots.length+' 个镜头','']
  for(const [index,{shot:s,start,end}] of schedule(graph.shots).entries()){
    const linesForShot=[String(index+1).padStart(3,'0')+'  '+s.title+'  ['+statusLabels[s.productionStatus]+']',
      '时码 '+timecode(start)+' → '+timecode(end)+'  |  时长 '+(s.durationMs===null?'待定':durationText(s.durationMs)+' 秒'),
      '来源 '+sourceName(graph,s)+'  |  镜头 ID '+s.id]
    const evidence=reviewEvidenceLabel(graph,s)
    if(evidence)linesForShot.push(evidence)
    if(s.nodeId)linesForShot.push('作品节点 '+s.nodeId)
    if(s.sourceBoardId)linesForShot.push('故事板 '+s.sourceBoardId+' / 卡片 '+s.sourceItemId)
    for(const [title,value] of [['景别',s.brief.shotSize],['机位',s.brief.cameraAngle],['运镜',s.brief.movement],['镜头 / 焦段',s.brief.lens],
      ['画面',s.brief.visual],['台词',s.brief.dialogue],['声音',s.brief.sound],['制作备注',s.brief.notes]])if(value)linesForShot.push(title+'　'+value)
    for(const p of s.pins){
      const a=graph.assets.find(a=>a.assetId===p.assetId && a.versionId===p.versionId)
      linesForShot.push('素材 · '+p.usageRole+'　'+(a?a.title+' · v'+a.version+' · '+availabilityName(a.availability):'原版本不可用')+'  ['+p.assetId+' / '+p.versionId+']')
    }
    lines.push(...linesForShot,'')
  }
  return lines.join('\n')
}
export function availabilityName(status:string){return ({available:'可用',missing:'文件缺失',hash_mismatch:'内容不匹配',unverified:'待核验'} as Record<string,string>)[status]??'待核验'}
