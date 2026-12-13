import { schedule, sourceName, type ProductionStatus, type Shot, type ShotGraph } from './model'

export const queueIssues = {
  duration:'时长待定',
  noPins:'缺固定素材',
  offline:'固定素材登记为失联',
  unverified:'固定素材待核验',
  manualApproval:'无固定素材验收记录',
  staleApproval:'固定素材验收记录需复核',
} as const

export type QueueIssue=keyof typeof queueIssues
export interface QueueFilters {
  query:string
  status:''|ProductionStatus
  source:''|Shot['sourceType']
  issue:''|'any'|QueueIssue
}
export const emptyFilters:QueueFilters={query:'',status:'',source:'',issue:''}
export const hasFilters=({query,status,source,issue}:QueueFilters)=>!!(query.trim() || status || source || issue)
export const sourceTypes:Record<Shot['sourceType'],string>={original:'原创建镜',node:'作品节点',board:'故事板分镜'}

export function productionQueue(graph:ShotGraph) {
  const assetKey=(assetId:string,versionId:string)=>assetId+':'+versionId
  const assets=new Map(graph.assets.map(asset=>[assetKey(asset.assetId,asset.versionId),asset]))
  const approvals=new Map(graph.reviewEvidence?.map(record=>[record.shotId,record]))
  return schedule(graph.shots).map((entry,index)=>{
    const {shot}=entry
    const issues:QueueIssue[]=[]
    if(shot.durationMs===null)issues.push('duration')
    if(!shot.pins.length)issues.push('noPins')
    const pinned=shot.pins.map(pin=>assets.get(assetKey(pin.assetId,pin.versionId)))
    if(pinned.some(asset=>!asset || asset.availability==='missing' || asset.availability==='hash_mismatch'))issues.push('offline')
    if(pinned.some(asset=>asset?.availability==='unverified'))issues.push('unverified')
    if(shot.productionStatus==='approved') {
      const approval=approvals.get(shot.id)
      if(!approval)issues.push('manualApproval')
      else if(!approval.applies)issues.push('staleApproval')
    }
    return {...entry,index,issues}
  })
}

export type QueueRow=ReturnType<typeof productionQueue>[number]

export function visibleQueue(graph:ShotGraph,rows:QueueRow[],filters:QueueFilters) {
  const query=filters.query.trim().toLocaleLowerCase()
  return rows.filter(({shot,issues})=>
    (!filters.status || filters.status===shot.productionStatus) &&
    (!filters.source || filters.source===shot.sourceType) &&
    (!filters.issue || (filters.issue==='any' ? issues.length>0 : issues.includes(filters.issue))) &&
    (!query || [shot.title,sourceName(graph,shot)].some(text=>text.toLocaleLowerCase().includes(query))))
}
