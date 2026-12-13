import {useEffect,useMemo,useRef,useState} from 'react'
import {ReviewMedia,type FrameState} from './ReviewMedia'
import {availabilityName,issues,reviewEvidenceLabel,schedule,sourceName,statusLabels,timecode,type Pin,type Shot,type ShotGraph} from './model'
import {cursorAt,parseReviewTime,playableEnd,reviewPins,type ReviewCursor} from './review'

export function ShotReview({projectId,graph,initialId,locked,frameRevision,onLocate,onStatus}:{
  projectId:string;graph:ShotGraph;initialId:string;locked:boolean;frameRevision:number
  onLocate:(id:string)=>void;onStatus:(shot:Shot,status:'approved'|'filmed',pin:Pin|null)=>void
}) {
  const rows=useMemo(()=>schedule(graph.shots),[graph.shots])
  const [cursor,setCursor]=useState<ReviewCursor>(()=>({index:Math.max(0,rows.findIndex(row=>row.shot.id===initialId)),offset:0n}))
  const [playing,setPlaying]=useState(false)
  const [position,setPosition]=useState('')
  const [positionError,setPositionError]=useState('')
  const [attempt,retry]=useState(0)
  const [pinIndex,selectPin]=useState<number>()
  const [media,setMedia]=useState<{key:string;state:FrameState}>()
  const [seekEpoch,setSeekEpoch]=useState(0)
  const current=useRef(cursor)
  current.current=cursor
  const row=rows[cursor.index]
  const entries=row?reviewPins(row.shot,graph.assets):[]
  const visual=entries.findIndex(entry=>entry.kind!=='unsupported'||!entry.version)
  const selectedPin=pinIndex??Math.max(0,visual)
  const entry=entries[selectedPin]
  const canPreview=!!entry?.version&&entry.kind!=='unsupported'&&
    (entry.version.availability==='available'||entry.version.availability==='unverified')
  const frameKey=JSON.stringify([row?.shot.id,entry?.pin.assetId,entry?.pin.versionId,attempt,frameRevision])
  const state=canPreview?(media?.key===frameKey?media.state:'loading'):'unavailable'
  const end=playableEnd(rows)
  const absolute=row?.start==null?null:row.start+cursor.offset
  const canPlay=row?.start!=null&&row.end!=null
  const showRange=end>0n&&end<=BigInt(Number.MAX_SAFE_INTEGER)

  function locate(next:ReviewCursor) {
    setCursor(next);selectPin(undefined);setPosition('');setPositionError('');setSeekEpoch(epoch=>epoch+1)
  }
  function choose(index:number) {
    if(!rows[index])return
    setPlaying(false);locate({index,offset:0n})
  }
  function seek(target:bigint) {
    const next=cursorAt(rows,target)
    if(next){setPlaying(false);locate(next)}
  }
  useEffect(()=>{
    const pauseWhenHidden=()=>{if(document.hidden)setPlaying(false)}
    document.addEventListener('visibilitychange',pauseWhenHidden)
    return ()=>document.removeEventListener('visibilitychange',pauseWhenHidden)
  },[])
  useEffect(()=>{
    if(!playing||locked||state==='loading'||row?.start==null||row.end==null)return
    const base=performance.now(), offset=current.current.offset
    const cut=row.end
    const duration=cut-row.start
    let frame=0
    function tick(now:number) {
      const elapsed=offset+BigInt(Math.max(0,Math.floor(now-base)))
      if(elapsed<duration){
        setCursor({index:cursor.index,offset:elapsed})
        frame=requestAnimationFrame(tick)
        return
      }
      const index=cursor.index+1
      if(rows[index]?.end!=null)locate(cursorAt(rows,cut+elapsed-duration)??{index,offset:0n})
      else{setCursor({index:cursor.index,offset:duration});setPlaying(false)}
    }
    frame=requestAnimationFrame(tick)
    return ()=>cancelAnimationFrame(frame)
  },[playing,locked,state,row,rows,cursor.index,seekEpoch])
  if(!row)return null
  function toggle(){
    if(playing){setPlaying(false);return}
    if(row?.start==null||row.end==null||locked)return
    if(cursor.offset===row.end-row.start){
      const index=rows[cursor.index+1]?.end!=null?cursor.index+1:0
      locate({index,offset:0n})
    }
    setPlaying(true)
  }
  const shot=row.shot
  const approved=shot.productionStatus==='approved'
  const evidence=graph.reviewEvidence?.find(record=>record.shotId===shot.id)
  const evidenceLabel=reviewEvidenceLabel(graph,shot)
  const mediaLabel=entry?.version?entry.version.title+' · v'+entry.version.version:'原版本不可用'
  const canApprove=state==='ready'&&!issues(shot,shot.durationMs).length&&shot.durationMs!=null&&!!shot.brief.visual.trim()
  return <section className="sh-review" aria-label="镜头审片">
    <div className="sh-head"><div><h3>{shot.title}</h3><small>{sourceName(graph,shot)}</small></div><span className="ev-grow"/>
      <button type="button" disabled={locked} onClick={()=>{setPlaying(false);onLocate(shot.id)}}>查看此镜头</button>
      {approved && <button type="button" disabled={locked} onClick={()=>{setPlaying(false);onStatus(shot,'filmed',null)}}>退回已拍摄</button>}
      {(!approved || !evidence?.applies) &&
        <button type="button" disabled={locked||!canApprove} onClick={()=>{setPlaying(false);if(canApprove&&entry)onStatus(shot,'approved',entry.pin)}}>
          {approved?'确认固定素材验收':'标记已验收'}</button>}
    </div>
    <div className="sh-review-frame">
      {canPreview&&entry?<ReviewMedia key={frameKey} projectId={projectId} entry={entry} offset={cursor.offset}
          playing={playing&&!locked} onFrame={state=>setMedia({key:frameKey,state})}/>:
        <div className="sh-empty"><strong>{!entry?'尚未绑定素材':!entry.version?'原版本不可用':
          entry.kind==='unsupported'?'此素材无法作为审片画面':availabilityName(entry.version.availability)}</strong>
          {shot.brief.visual&&<p>{shot.brief.visual}</p>}
        </div>}
    </div>
    <div className="sh-review-details">
      {entries.length>0&&<label>固定素材版本<select aria-label="审片素材版本" value={selectedPin} disabled={locked}
        onChange={event=>{setPlaying(false);selectPin(Number(event.target.value))}}>
        {entries.map(({version,pin},index)=><option key={pin.versionId+'-'+pin.usageRole} value={index}>
          {version?version.title+' · v'+version.version:'原版本不可用'} · {pin.usageRole}
        </option>)}
      </select></label>}
      <span>{entry?mediaLabel+' · '+entry.pin.usageRole:'镜头占位'}</span>
      {canPreview&&state==='unavailable'&&<button type="button" onClick={()=>{setPlaying(false);retry(value=>value+1)}}>重新核验此版本</button>}
      <span>制作状态 · {statusLabels[shot.productionStatus]}</span>
      {evidenceLabel && <span>{evidenceLabel}</span>}
    </div>
    <div className="sh-review-controls">
      <button type="button" disabled={locked||cursor.index===0} onClick={()=>choose(cursor.index-1)}>上一镜</button>
      <button type="button" disabled={locked||!canPlay} onClick={toggle}>{playing?'暂停审片':'播放审片'}</button>
      <button type="button" disabled={locked||cursor.index+1>=rows.length} onClick={()=>choose(cursor.index+1)}>下一镜</button>
      <output aria-label="审片时码" aria-live="off">{timecode(absolute)} / {timecode(end)}</output>
      {showRange&&<input type="range" aria-label="审片时间轴" min={0} max={Number(end)} step={1}
        value={Number(absolute??end)} disabled={locked} onChange={event=>seek(BigInt(event.target.value))}/>}
      <form onSubmit={event=>{
        event.preventDefault()
        const target=parseReviewTime(position)
        if(end===0n||target===undefined||target>end){setPositionError('请输入已知时间范围内的时码，例如 00:00:03.250。');return}
        seek(target)
      }}><input aria-label="跳转时码" placeholder="00:00:00.000" value={position} disabled={locked}
        onChange={event=>{setPosition(event.target.value);setPositionError('')}}/>
        <button type="submit" disabled={locked||end===0n}>定位</button></form>
    </div>
    {positionError&&<p role="alert">{positionError}</p>}
    {rows.some(item=>item.end===null)&&<p>时长待定的镜头及其后续镜头可逐镜查看。填写时长后就能接续播放。</p>}
    <ol className="sh-review-order" aria-label="审片镜序">{rows.map((item,index)=><li key={item.shot.id}>
      <button type="button" disabled={locked} aria-current={index===cursor.index?'step':undefined} onClick={()=>choose(index)}>
        {index+1} · {item.shot.title} · {timecode(item.start)}
      </button></li>)}</ol>
  </section>
}
