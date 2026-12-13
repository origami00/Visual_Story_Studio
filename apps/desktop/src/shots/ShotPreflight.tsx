import { useEffect, useMemo, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Dialog } from '../UI'
import { readShots, statusLabels, timecode, type Pin, type ShotGraph } from './model'
import { productionQueue, queueIssues } from './productionQueue'

const PAGE_SIZE=24
const fileStates = {
  missing:'项目文件缺失',
  changed:'文件内容不匹配',
  unavailable:'项目文件无法读取',
  unregistered:'原固定版本不可用',
  present_hash_unchecked:'文件存在，哈希尚未核验',
} as const
type PinProblem=Pin & {state:keyof typeof fileStates}
interface FileRow {
  shotId:string
  pins:number
  offlinePins:number
  uncheckedPins:number
  pinProblems?:PinProblem[]
}
interface FileCheck {
  shotRevision:number
  clips:FileRow[]
}
interface Props {
  projectId:string;workId:string;documentId:string
  onClose:()=>void
  onLocate:(graph:ShotGraph,id:string)=>void
}
interface Snapshot {graph:ShotGraph;files:FileRow[]}

function preflightMatches(graph:ShotGraph,result:FileCheck) {
  return result.shotRevision===graph.revision && result.clips.length===graph.shots.length &&
    result.clips.every((row,index)=>{
      const shot=graph.shots[index]
      const problems=row.pinProblems??[]
      const unchecked=problems.filter(item=>item.state==='present_hash_unchecked').length
      return row.shotId===shot.id && row.pins===shot.pins.length &&
        row.uncheckedPins===unchecked && row.offlinePins===problems.length-unchecked &&
        problems.every(pin=>Object.hasOwn(fileStates,pin.state) &&
          shot.pins.some(current=>current.assetId===pin.assetId && current.versionId===pin.versionId && current.usageRole===pin.usageRole))
    })
}

export function ShotPreflight({projectId,workId,documentId,onClose,onLocate}:Props) {
  const [snapshot,setSnapshot]=useState<Snapshot|null>(null)
  const [error,setError]=useState('')
  const [attempt,refresh]=useState(0)
  const [page,setPage]=useState(0)
  useEffect(()=>{
    let live=true
    setSnapshot(null);setError('');setPage(0)
    async function check() {
      const graph=await readShots(projectId,workId)
      if(!live)return
      if(!graph.shots.length) {
        setSnapshot({graph,files:[]})
        return
      }
      const result=await invoke<FileCheck>('preview_edit_exchange',{
        request:{projectId,workId,documentId,shotRevision:graph.revision,purpose:'productionPreflight'},
      })
      if(!live)return
      if(!preflightMatches(graph,result))throw Error('REVISION_CONFLICT')
      setSnapshot({graph,files:result.clips})
    }
    void check().catch(reason=>{
      if(!live)return
      const code=reason instanceof Error?reason.message:String(reason)
      setError(code==='REVISION_CONFLICT'?'已保存的镜头表发生变化，请重新检查。':
        code==='EDIT_EXCHANGE_LIMIT'?'当前镜头表超出本次检查可读取的镜头数。':
          '无法完成作品的交付前检查，请重新读取。')
    })
    return ()=>{live=false}
  },[projectId,workId,documentId,attempt])

  const rows=useMemo(()=>snapshot?productionQueue(snapshot.graph).map(row=>({
    ...row,
    registered:row.issues.filter(issue=>issue!=='offline' && issue!=='unverified'),
    fileProblems:snapshot.files[row.index]?.pinProblems??[],
  })):[],[snapshot])
  const flagged=useMemo(()=>rows.filter(row=>row.registered.length || row.fileProblems.length),[rows])
  const totalPages=Math.ceil(flagged.length/PAGE_SIZE)
  const pins=snapshot?.files.reduce((sum,row)=>sum+row.pins,0)??0
  const verified=snapshot?.files.reduce((sum,row)=>sum+row.pins-row.offlinePins-row.uncheckedPins,0)??0
  const hasUnchecked=snapshot?.files.some(row=>row.uncheckedPins>0)
  const assets=useMemo(()=>new Map(snapshot?.graph.assets.map(asset=>[asset.versionId,asset])),[snapshot])
  return <Dialog title="交付前检查" busy={false} error={error} close={onClose}>
    <div className="sh-production-check">
      {!snapshot && !error && <p role="status">正在读取全作品的已保存镜头并核验固定素材…</p>}
      {snapshot && !rows.length && <p>当前作品没有已保存的镜头。</p>}
      {snapshot && rows.length>0 && <>
        <p role="status">{rows.length} 个已保存镜头 · 修订 {snapshot.graph.revision} · {flagged.length} 个有待办</p>
        {pins>0 && <p>已核验 {verified} / {pins} 项固定素材绑定的文件哈希</p>}
        {hasUnchecked && <p>部分文件超出本次哈希读取预算，仍待核验。</p>}
        {!flagged.length && <p>本次检查未发现时长、固定素材或已有验收记录问题。</p>}
        {flagged.length>0 && <ol className="sh-preflight-rows" aria-label="交付待办">
          {flagged.slice(page*PAGE_SIZE,(page+1)*PAGE_SIZE).map(row=><li key={row.shot.id}>
            <div><strong>{row.index+1} · {row.shot.title}</strong>
              <span>{timecode(row.start)} · {statusLabels[row.shot.productionStatus]}</span>
              <button type="button" aria-label={'定位镜头 · '+row.shot.title}
                onClick={()=>onLocate(snapshot.graph,row.shot.id)}>定位镜头</button></div>
            <ul>{row.registered.map(issue=><li key={issue}>{queueIssues[issue]}</li>)}
              {row.fileProblems.map(problem=>{
                const version=assets.get(problem.versionId)
                return <li key={problem.versionId+':'+problem.usageRole}>{problem.usageRole}
                  {version?.assetId===problem.assetId && ' · '+version.title+' · v'+version.version} · {fileStates[problem.state]}</li>
              })}</ul>
          </li>)}</ol>}
        {totalPages>1 && <div className="sh-preflight-pages">
          <button type="button" disabled={page===0} onClick={()=>setPage(value=>value-1)}>上一页</button>
          <span>{page+1} / {totalPages}</span>
          <button type="button" disabled={page+1>=totalPages} onClick={()=>setPage(value=>value+1)}>下一页</button>
        </div>}
      </>}
    </div>
    <div className="actions">
      <button type="button" onClick={onClose}>返回镜头表</button>
      <button type="button" disabled={!snapshot && !error} onClick={()=>refresh(value=>value+1)}>重新检查</button>
    </div>
  </Dialog>
}
