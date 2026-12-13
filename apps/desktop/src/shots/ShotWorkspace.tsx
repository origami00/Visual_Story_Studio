import {useEffect,useLayoutEffect,useMemo,useRef,useState,type KeyboardEvent} from 'react'
import {Icon} from '../Icons'
import {native} from '../native'
import {ShotEditor} from './ShotEditor'
import {ShotAssembly} from './ShotAssembly'
import {EditExchange,type EditExchangeContext} from './EditExchange'
import {ShotReview} from './ShotReview'
import {ShotSourceReview,type ShotSourceContext} from './ShotSourceReview'
import {ShotPreflight} from './ShotPreflight'
import {ShotSubtitles} from './ShotSubtitles'
import {ShotQueueFilters} from './ShotQueueFilters'
import {emptyFilters,hasFilters,productionQueue,queueIssues,visibleQueue} from './productionQueue'
import {delivery,durationText,fromSource,issues,mutateShots,newShot,parseDuration,readShots,reviewEvidenceLabel,sourceName,statusLabels,timecode,
  type Action,type Shot,type ShotGraph,type ShotRequest,type ShotWorkspaceProps} from './model'
import '../events/events.css'
import './shots.css'

export function ShotWorkspace(props:ShotWorkspaceProps){
  return <Workspace key={JSON.stringify([props.projectId,props.workId,props.documentId,props.initialBoardId,props.initialCardId])} {...props}/>
}
function Workspace({projectId,workId,documentId,initialBoardId,initialCardId,onClose,onDirtyChange}:ShotWorkspaceProps){
  const [graph,setGraph]=useState<ShotGraph|null>(null)
  const [selected,setSelected]=useState('')
  const [review,setReview]=useState(false)
  const [exchange,setExchange]=useState<EditExchangeContext|null>(null)
  const [sourceReview,setSourceReview]=useState<ShotSourceContext|null>(null)
  const [preflight,setPreflight]=useState(false)
  const [assembly,setAssembly]=useState(false)
  const [assemblyPending,setAssemblyPending]=useState(false)
  const [subtitles,setSubtitles]=useState(false)
  const [filters,setFilters]=useState(emptyFilters)
  const [sourcePending,setSourcePending]=useState(false)
  const [publishing,setPublishing]=useState(false)
  const [refreshFrame,setRefreshFrame]=useState(0)
  const [draft,setDraft]=useState<Shot|null>(null)
  const [seconds,setSeconds]=useState('')
  const [readAttempt,setReadAttempt]=useState(0)
  const [loading,setLoading]=useState(true)
  const [error,setError]=useState(''),[notice,setNotice]=useState('')
  const [busy,setBusy]=useState(false)
  const [pending,setPending]=useState<ShotRequest|null>(null)
  const [conflict,setConflict]=useState(false)
  const [confirm,setConfirm]=useState<''|'remove'|'discard'|'close'>('')
  const [closing,setClosing]=useState(false)
  const [composing,setComposing]=useState(false)
  const [origin,setOrigin]=useState('')
  const lock=useRef(false),live=useRef(false)
  const shotList=useRef<HTMLOListElement>(null)
  const notify=useRef(onDirtyChange);notify.current=onDirtyChange
  const stored=graph?.shots.find(s=>s.id===selected)
  const shot=draft??stored
  const secondsShown=draft?seconds:durationText(stored?.durationMs??null)
  const changed=!!draft && (!stored || JSON.stringify(draft)!==JSON.stringify(stored) || seconds!==durationText(stored.durationMs))
  const guarded=changed || composing || busy || !!pending || !!confirm || publishing || sourcePending || assemblyPending
  const locked=busy || !!pending || conflict || !!confirm || !!exchange || !!sourceReview || preflight || subtitles || assembly
  const scheduleRows=useMemo(()=>graph?productionQueue(graph):[],[graph])
  const visible=useMemo(()=>graph?visibleQueue(graph,scheduleRows,filters):[],[graph,scheduleRows,filters])
  const filtered=hasFilters(filters)
  const selectedHidden=!!stored && !visible.some(row=>row.shot.id===stored.id)
  const index=graph?.shots.findIndex(s=>s.id===selected)??-1
  const missing=graph?.shots.filter(s=>s.durationMs===null).length??0
  const known=graph?.shots.reduce((sum,s)=>sum+BigInt(s.durationMs??0),0n)??0n
  const availableSources=graph?.sources.filter(s=>s.active)??[]
  const source=availableSources.find(s=>s.itemId===origin)
  useLayoutEffect(()=>{live.current=true;return()=>{live.current=false;notify.current?.(false)}},[])
  useLayoutEffect(()=>{notify.current?.(guarded)},[guarded])
  useEffect(()=>{if(closing && !guarded)onClose()},[closing,guarded,onClose])
  useEffect(()=>{
    let active=true
    setLoading(true);setError('')
    readShots(projectId,workId).then(g=>{
      if(!active)return
      setGraph(g)
      const source=g.sources.find(s=>s.active && (!initialBoardId || s.boardId===initialBoardId) && (!initialCardId || s.itemId===initialCardId))
      setOrigin(source?.itemId??'')
      setSelected((initialCardId?g.shots.find(s=>s.sourceItemId===initialCardId)?.id:'')||g.shots[0]?.id||'')
      if((initialCardId || initialBoardId) && !source)setNotice('原分镜已停用或不在当前作品，可另选来源。')
    }).catch(()=>{if(active)setError('无法读取作品镜头表，请重试。')}).finally(()=>{if(active)setLoading(false)})
    return()=>{active=false}
  },[projectId,workId,initialBoardId,initialCardId,readAttempt])
  function begin(s:Shot){setDraft(s);setSelected(s.id);setSeconds(durationText(s.durationMs));setNotice('');setError('')}
  function edit(s:Shot){
    if(locked || lock.current)return
    if(!draft)setSeconds(secondsShown)
    setDraft(s);setError('');setNotice('')
  }
  function select(id:string){setSelected(id);setDraft(null);setNotice('');setError('')}
  function showShot(id:string) {
    setFilters(emptyFilters);setReview(false);select(id)
    requestAnimationFrame(()=>shotList.current?.querySelector<HTMLButtonElement>(`[data-shot-id="${CSS.escape(id)}"]`)?.focus())
  }
  function close(){
    if(busy || composing || pending || publishing || sourcePending || assemblyPending)return
    if(sourceReview){setSourceReview(null);return}
    if(exchange){setExchange(null);return}
    if(preflight){setPreflight(false);return}
    if(subtitles){setSubtitles(false);return}
    if(assembly){setAssembly(false);return}
    if(changed || conflict){setConfirm('close');return}
    onClose()
  }
  async function submit(action?:Action){
    if(lock.current || !graph || (!action && !pending))return
    const req=pending??{projectId,workId,documentId,expectedRevision:graph.revision,commandId:crypto.randomUUID(),action:action!}
    lock.current=true;setBusy(true);setConfirm('');setError('');setNotice('')
    try{
      const next=await mutateShots(req)
      if(!live.current)return
      setGraph(next);setPending(null);setDraft(null)
      const id=req.action.kind==='putShot'?req.action.shot.id:
        req.action.kind==='assembleBoardShots'?(req.action.cards[0]?.shotId??''):req.action.id
      setSelected(next.shots.some(s=>s.id===id)?id:next.shots[Math.min(Math.max(0,index),next.shots.length-1)]?.id??'')
      setNotice('已保存到作品')
    }catch(error){
      if(!live.current)return
      const code=String(error)
      if(code.includes('REVISION_CONFLICT')){setPending(null);setConflict(true);setError('镜头表已有新版本。请读取最新内容，或将本稿保留为新镜头。')}
      else if(['ASSET_FILE_CHANGED','ASSET_FILE_MISSING','ASSET_SCOPE_INVALID','ASSET_NOT_AVAILABLE','ASSET_PREVIEW_UNSUPPORTED'].some(c=>code.includes(c))){
        setPending(null);setRefreshFrame(value=>value+1);setError('固定素材版本未通过校验。请核对源文件和镜头绑定。')
      }else if(['COMMAND_INVALID','SHOT_SCOPE_INVALID','SHOT_BRIEF_INCOMPLETE','IDEMPOTENCY_KEY_REUSED','PROJECT_BUSY','MIGRATION_SQL_FAILED',
        'SHOT_DATA_INVALID','COMMAND_PERMISSION_DENIED','HISTORY_INVALID','TARGET_NOT_FOUND'].some(c=>code.includes(c))){
        setPending(null);setError(code.includes('PROJECT_BUSY')?'项目忙，请稍后再试。':'保存被拒绝，请核对镜头来源、素材版本和制作字段。')
      }else{setPending(req);setError('保存结果未知，请核对原提交。')}
    }finally{lock.current=false;if(live.current)setBusy(false)}
  }
  function save(){
    if(!shot || composing || locked || selectedHidden || lock.current)return
    const ms=parseDuration(secondsShown)
    const errors=issues(shot,ms)
    if(errors.length || ms===undefined){setError(errors.join(' '));return}
    void submit({kind:'putShot',shot:{...shot,durationMs:ms}})
  }
  function shift(direction:-1|1) {
    if(!graph || index<0 || changed || locked || filtered || lock.current)return
    const at=index+direction
    if(at<0 || at>=graph.shots.length)return
    const beforeId=direction<0?graph.shots[at].id:graph.shots[at+1]?.id??null
    void submit({kind:'moveShot',id:graph.shots[index].id,beforeId})
  }
  async function reload(keep:boolean) {
    if(lock.current)return
    lock.current=true;setBusy(true)
    try{
      const next=await readShots(projectId,workId)
      if(!live.current)return
      setGraph(next);setConflict(false);setError('')
      if(keep && draft){
        const copy={...draft,id:crypto.randomUUID(),title:Array.from(draft.title).slice(0,145).join('')+' · 副本'}
        setDraft(copy);setSelected(copy.id);setNotice('本稿已保留为新镜头，可继续保存。')
      }else select(next.shots.find(s=>s.id===selected)?.id??next.shots[0]?.id??'')
    }catch{if(live.current)setError('读取失败，当前内容仍保留。')}
    finally{lock.current=false;if(live.current)setBusy(false)}
  }
  async function exportSheet() {
    if(guarded || conflict || lock.current)return
    lock.current=true;setBusy(true);setError('');setNotice('')
    try{
      const latest=await readShots(projectId,workId)
      if(!live.current)return
      setGraph(latest);setDraft(null);setSelected(id=>latest.shots.some(s=>s.id===id)?id:latest.shots[0]?.id??'')
      if(!latest.shots.length){setError('镜头表为空，无法生成交付单。');return}
      const path=await native.export(latest.workTitle+' - 镜头交付单',delivery(latest))
      if(live.current)setNotice(path?'已导出镜头交付单 · '+path:'已取消导出')
    }catch{if(live.current)setError('未能导出交付单，请检查保存位置并重试。')}
    finally{lock.current=false;if(live.current)setBusy(false)}
  }
  function keys(e:KeyboardEvent) {
    if(e.nativeEvent.isComposing || e.keyCode===229)return
    if(e.key==='Escape' && (guarded || conflict)){
      e.preventDefault();e.stopPropagation();if(confirm)setConfirm('');else close();return
    }
    if((e.ctrlKey||e.metaKey) && e.key.toLowerCase()==='s'){
      e.preventDefault();if(changed)save()
    }
  }
  const uiDisabled=changed || composing || locked || loading
  return <section className="ev-shell sh-shell" aria-label="分镜与镜头管理" onKeyDown={keys}
    onCompositionStartCapture={()=>setComposing(true)} onCompositionEndCapture={()=>setComposing(false)}>
    <header className="ev-top"><span className="ev-app-icon"><Icon name="film" size={20}/></span><h2>分镜与镜头管理</h2>
      <span className="ev-grow"/><span className="ev-status" role="status">{busy?'正在处理…':notice || (changed?'有未保存的镜头更改':'')}</span>
      <button className="ev-icon-btn" type="button" aria-label="关闭镜头管理" disabled={busy || !!pending} onClick={close}><Icon name="close"/></button></header>
    {error && <div className="sh-alert" role="alert">{error}
      {!graph && !loading && <button onClick={()=>setReadAttempt(n=>n+1)}>重试读取</button>}
      {pending && <button disabled={busy} onClick={()=>void submit()}>重试原提交</button>}
      {conflict && <>{draft && <button disabled={busy} onClick={()=>void reload(true)}>保留为新镜头</button>}
        <button disabled={busy} onClick={()=>void reload(false)}>使用最新镜头表</button></>}</div>}
    {confirm && <div className="sh-alert" role="alert">{confirm==='remove'?'从当前作品的镜头表移除所选镜头？':'放弃本次未保存的镜头更改？'}
      <button autoFocus onClick={()=>setConfirm('')}>继续编辑</button>
      <button onClick={()=>{
        if(confirm==='remove' && shot){void submit({kind:'removeShot',id:shot.id});return}
        const exit=confirm==='close';setConfirm('');setConflict(false);select(stored?.id??graph?.shots[0]?.id??'')
        if(exit)setClosing(true)
      }}>{confirm==='remove'?'确认移除':confirm==='close'?'放弃并关闭':'放弃更改'}</button></div>}
    {loading?<p className="sh-padding">正在读取镜头表…</p>:graph && <>
      <div className="sh-summary"><div><small>作品镜头表</small><h3>{graph.workTitle}</h3></div>
        <div><small>镜头数</small><strong>{graph.shots.length}</strong></div>
        <div><small>{missing?'已知时长':'总时长'}</small><strong>{timecode(known)}</strong>{!!missing && <small>{missing} 个镜头时长待定</small>}</div>
        <div><small>制作已验收</small><strong>{graph.shots.filter(s=>s.productionStatus==='approved').length}</strong></div>
        <button type="button" disabled={uiDisabled || !graph.shots.length} onClick={()=>setReview(value=>!value)}>{review?'返回镜头表':'镜头审片'}</button>
        <button type="button" disabled={uiDisabled || review || !graph.shots.length} onClick={()=>setPreflight(true)}>交付前检查</button>
        <button type="button" disabled={uiDisabled || review || !graph.shots.length}
          onClick={()=>setExchange({projectId,workId,documentId,shotRevision:graph.revision})}>剪辑时间线交换</button>
        <button type="button" disabled={uiDisabled || review} onClick={()=>setSubtitles(true)}>导出对白字幕</button>
        <button disabled={uiDisabled || review || !graph.shots.length} onClick={()=>void exportSheet()}><Icon name="download" size={14}/>导出交付单</button></div>
      {review?<ShotReview projectId={projectId} graph={graph} initialId={selected} locked={locked} frameRevision={refreshFrame}
        onLocate={showShot}
        onStatus={(shot,productionStatus,pin)=>void submit({kind:'reviewShot',id:shot.id,productionStatus,pin})}/>:
      <div className="sh-body"><section className="sh-list" aria-label="镜头顺序"><div className="sh-head"><h3><Icon name="film" size={16}/>拍摄镜头</h3>
        <button className="ev-primary" disabled={uiDisabled} onClick={()=>begin(newShot())}><Icon name="plus" size={14}/>新建镜头</button></div>
        {!!scheduleRows.length && <ShotQueueFilters filters={filters} change={setFilters} disabled={changed || locked || loading}
          visible={visible.length} total={scheduleRows.length}/>}
        {!!availableSources.length && <div className="sh-import"><select aria-label="选择故事板分镜" disabled={uiDisabled} value={source?.itemId??''}
          onChange={e=>setOrigin(e.target.value)}>{!source && <option value="">选择故事板分镜</option>}
          {availableSources.map(s=><option key={s.itemId} value={s.itemId}>{s.boardTitle} / {s.title}</option>)}</select>
          <button disabled={uiDisabled || !source} onClick={()=>{if(source)begin(fromSource(source,graph.assets))}}>从分镜建镜</button>
          {availableSources.some(item=>item.boardType==='storyboard') &&
            <button type="button" disabled={uiDisabled} onClick={()=>setAssembly(true)}>批量从分镜建镜</button>}</div>}
        {visible.length?<ol ref={shotList}>{visible.map(({shot:s,start,index:position,issues:todos})=><li key={s.id}>
          <button data-shot-id={s.id} disabled={uiDisabled} aria-pressed={selected===s.id} aria-label={'选择镜头 · '+s.title} onClick={()=>select(s.id)}
            onKeyDown={e=>{if(!e.altKey || !['ArrowUp','ArrowDown'].includes(e.key))return;e.preventDefault();if(s.id===selected)shift(e.key==='ArrowUp'?-1:1)}}>
            <span className="sh-number">{String(position+1).padStart(3,'0')}</span>
            <span><strong>{s.title}</strong><small>{timecode(start)} · {s.durationMs===null?'时长待定':durationText(s.durationMs)+' 秒'}</small>
              {todos.some(todo=>todo!=='duration') && <small className="sh-queue-todos">{todos.filter(todo=>todo!=='duration').map(todo=>queueIssues[todo]).join(' · ')}</small>}</span>
            <em data-status={s.productionStatus}>{statusLabels[s.productionStatus]}</em></button></li>)}</ol>:<div className="sh-empty"><Icon name="film" size={27}/>
              {scheduleRows.length?<h3>没有符合筛选的镜头</h3>:<><h3>尚无制作镜头</h3><p>新建镜头，或将故事板分镜带入镜头表。</p></>}</div>}
        {!!graph.shots.length && <div className="sh-list-actions"><button disabled={uiDisabled || filtered || index<=0} onClick={()=>shift(-1)}><Icon name="up" size={13}/>前移镜头</button>
          <button disabled={uiDisabled || filtered || index<0 || index>=graph.shots.length-1} onClick={()=>shift(1)}><Icon name="down" size={13}/>后移镜头</button>
          {filtered && <small>清除筛选后可调整顺序</small>}</div>}
      </section><section className="sh-detail" aria-label="镜头详情">
        {selectedHidden && <div className="sh-queue-hidden">
          <span>当前镜头在筛选结果之外。</span><button disabled={uiDisabled} onClick={()=>showShot(stored.id)}>在完整镜头表中定位</button>
        </div>}
        {shot?<><div className="sh-head"><div><h3>{shot.title||'新镜头'}</h3><small>{sourceName(graph,shot)}</small>
          {!changed && stored?.productionStatus==='approved' && <small className="sh-review-evidence">{reviewEvidenceLabel(graph,stored)}</small>}</div>
          {stored?.sourceType==='board' && <button type="button" disabled={uiDisabled || selectedHidden}
            onClick={()=>setSourceReview({projectId,workId,documentId,shotId:stored.id})}>核对分镜来源</button>}
          <span className="ev-grow"/>{changed?<button disabled={locked} onClick={()=>setConfirm('discard')}>放弃更改</button>:
            <button disabled={locked || !stored || selectedHidden} onClick={()=>setConfirm('remove')}><Icon name="trash" size={13}/>移除镜头</button>}
          <button className="ev-primary" disabled={!changed || locked} onClick={save}><Icon name="saved" size={14}/>保存镜头</button></div>
          <ShotEditor key={shot.id} projectId={projectId} graph={graph} shot={shot} seconds={secondsShown} locked={locked || selectedHidden}
            change={edit} duration={value=>{if(!draft)setDraft(shot);setSeconds(value);setError('');setNotice('')}}/></>:
          <div className="sh-empty"><Icon name="view" size={28}/><p>选择镜头后可编辑摄影、台词和制作信息。</p></div>}
      </section></div>}
    </>}
    {exchange&&<EditExchange context={exchange} onPublishing={setPublishing} onClose={()=>{if(!publishing)setExchange(null)}}
      onReload={()=>{setExchange(null);void reload(false)}}/>}
    {assembly && <ShotAssembly projectId={projectId} workId={workId} documentId={documentId} initialBoardId={source?.boardId}
      onPending={setAssemblyPending} onClose={()=>setAssembly(false)}
      onReload={()=>{setAssembly(false);void reload(false)}}
      onSaved={(updated,ids)=>{
        const createdIds=new Set(ids)
        const saved=updated.shots.filter(shot=>createdIds.has(shot.id))
        setAssembly(false);setGraph(updated);setFilters(emptyFilters)
        select(saved[0]?.id??updated.shots[0]?.id??'')
        setNotice(saved.length===ids.length?'已保存 '+ids.length+' 条镜头草稿':'已核对原提交并读取最新镜头表。')
      }}/>}
    {subtitles && graph && <ShotSubtitles projectId={projectId} workId={workId} shotRevision={graph.revision}
      onPublishing={setPublishing} onClose={()=>{if(!publishing)setSubtitles(false)}}
      onReload={()=>{setSubtitles(false);void reload(false)}}/>}
    {preflight && <ShotPreflight projectId={projectId} workId={workId} documentId={documentId}
      onClose={()=>setPreflight(false)} onLocate={(snapshot,id)=>{setPreflight(false);setGraph(snapshot);showShot(id)}}/>}
    {sourceReview&&<ShotSourceReview context={sourceReview} onPending={setSourcePending}
      onClose={()=>{setSourceReview(null);if(sourcePending)void reload(false)}}
      onSaved={(updated,id)=>{
        setSourceReview(null);setGraph(updated)
        select(updated.shots.some(item=>item.id===id)?id:updated.shots[0]?.id??'')
        setNotice('已采用所选分镜内容')
      }}/>}
  </section>
}
