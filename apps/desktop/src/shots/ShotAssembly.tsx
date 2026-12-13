import {useEffect,useMemo,useRef,useState} from 'react'
import {Dialog} from '../UI'
import {availabilityName,fromSource,mutateShots,readShots,type ShotGraph,type ShotRequest,type Source} from './model'

interface Props {
  projectId:string;workId:string;documentId:string;initialBoardId?:string;
  onClose:()=>void;onPending:(pending:boolean)=>void;onReload:()=>void;
  onSaved:(graph:ShotGraph,shotIds:string[])=>void
}
interface CardPreview {
  source:Source;existing:number;visual:string;nodeTitle:string;imageTitle:string;problem:string
}

function previewCards(graph:ShotGraph,sources:Source[]):CardPreview[] {
  const unique=new Map<string,number>()
  for(const shot of graph.shots){
    if(shot.sourceBoardId===sources[0]?.boardId && shot.sourceItemId){
      unique.set(shot.sourceItemId,(unique.get(shot.sourceItemId)??0)+1)
    }
  }
  return sources.map(source=>{
    const image=graph.assets.find(asset=>source.assetId===asset.assetId && source.versionId===asset.versionId)
    const node=graph.nodes.find(entry=>entry.id===source.nodeId)
    const visual=source.description
    const problem=source.nodeId && !node?'关联作品节点已停用或超出当前作品。':
      source.versionId && image?.availability!=='available'?'分镜固定图片缺失或不可用。':''
    return {
      source,visual,existing:unique.get(source.itemId)??0,problem,
      nodeTitle:node?.title??(source.nodeId?'不可用':'未绑定'),
      imageTitle:image ? image.title+' · v'+image.version+' · '+availabilityName(image.availability):
        source.versionId?'原版本不可用':'未绑定',
    }
  })
}

function conflictText(code:string){
  switch(code){
    case 'REVISION_CONFLICT':return '镜头表已更新。请重新读取并选择分镜。'
    case 'SHOT_ASSEMBLY_SOURCE_CHANGED':return '故事板、卡片内容或顺序已更新，也可能已停用。请重新读取故事板。'
    case 'SHOT_ASSEMBLY_DUPLICATE':return '此卡片的镜头关联已变化。请读取最新镜头表并重新确认重复建镜。'
    case 'SHOT_ASSEMBLY_NODE_UNAVAILABLE':return '此卡片的关联作品节点已停用或超出当前作品。'
    case 'SHOT_ASSEMBLY_ASSET_UNAVAILABLE':
    case 'ASSET_NOT_AVAILABLE':
    case 'ASSET_FILE_MISSING':return '此卡片的固定图片版本已缺失或不可用。'
    case 'ASSET_FILE_CHANGED':return '此卡片的固定图片文件与已登记版本不符。'
    case 'ASSET_SCOPE_INVALID':
    case 'ASSET_PREVIEW_UNSUPPORTED':return '此卡片的固定图片未通过项目或格式校验。'
    default:return ''
  }
}

export function ShotAssembly({projectId,workId,documentId,initialBoardId,onClose,onPending,onReload,onSaved}:Props){
  const [graph,setGraph]=useState<ShotGraph>()
  const [boardId,setBoardId]=useState(initialBoardId??'')
  const [selected,setSelected]=useState<ReadonlySet<string>>(new Set())
  const [attempt,setAttempt]=useState(0)
  const [loading,setLoading]=useState(true)
  const [busy,setBusy]=useState(false)
  const [outcome,setOutcome]=useState<'editing'|'stale'|'unknown'>('editing')
  const [error,setError]=useState('')
  const [failed,setFailed]=useState('')
  const pending=useRef<ShotRequest|null>(null)
  const locked=useRef(false)
  const live=useRef(false)
  const boards=useMemo(()=>{
    const groups=new Map<string,Source[]>()
    for(const source of graph?.sources??[]){
      if(!source.active || source.boardType!=='storyboard')continue
      const group=groups.get(source.boardId)
      if(group)group.push(source)
      else groups.set(source.boardId,[source])
    }
    return groups
  },[graph])
  const board=boards.get(boardId)??boards.values().next().value
  const rows=useMemo(()=>graph&&board?previewCards(graph,board):[],[graph,board])
  const batch=rows.filter(row=>!row.problem && selected.has(row.source.itemId))
  const editable=!loading && !busy && outcome==='editing'

  useEffect(()=>{
    live.current=true
    return ()=>{live.current=false;onPending(false)}
  },[onPending])
  useEffect(()=>{
    let active=true
    setLoading(true);setError('');setFailed('');setGraph(undefined);setOutcome('editing');setSelected(new Set())
    pending.current=null
    readShots(projectId,workId).then(data=>{if(active)setGraph(data)})
      .catch(()=>{if(active)setError('无法读取已保存的故事板和镜头表。')})
      .finally(()=>{if(active)setLoading(false)})
    return ()=>{active=false}
  },[projectId,workId,attempt])
  function select(id:string,value:boolean){
    setSelected(previous=>{
      const next=new Set(previous)
      if(value)next.add(id)
      else next.delete(id)
      return next
    })
  }
  function close(){
    if(locked.current || outcome==='unknown')return
    onClose()
  }
  async function submit(retry=false){
    if(locked.current)return
    const request=retry?pending.current:graph&&board&&editable&&batch.length?{
      projectId,workId,documentId,expectedRevision:graph.revision,commandId:crypto.randomUUID(),
      action:{kind:'assembleBoardShots' as const,boardId:board[0].boardId,boardRevision:board[0].boardRevision,
        cards:batch.map(row=>({
          cardId:row.source.itemId,sourceFingerprint:row.source.fingerprint,
          shotId:fromSource(row.source,graph.assets).id,allowDuplicate:row.existing>0,
        }))},
    }:null
    if(!request || request.action.kind!=='assembleBoardShots')return
    pending.current=request;locked.current=true;setBusy(true);onPending(true);setError('');setFailed('')
    let unknown=false
    try{
      const updated=await mutateShots(request)
      if(live.current)onSaved(updated,request.action.cards.map(card=>card.shotId))
    }catch(reason){
      if(!live.current)return
      const [code,cardId]=String(reason instanceof Error?reason.message:reason).split(':')
      const message=conflictText(code)
      if(message){
        const title=rows.find(row=>row.source.itemId===cardId)?.source.title
        setFailed(cardId??'');setOutcome('stale');setError(title?title+' · '+message:message)
      }else if(['COMMAND_INVALID','SHOT_SCOPE_INVALID','SHOT_ASSEMBLY_ID_IN_USE','PROJECT_BUSY','COMMAND_PERMISSION_DENIED',
        'IDEMPOTENCY_KEY_REUSED','SHOT_DATA_INVALID','HISTORY_INVALID','TARGET_NOT_FOUND','MIGRATION_SQL_FAILED'].includes(code)){
        setOutcome('editing')
        setError(code==='PROJECT_BUSY'?'项目正在处理其他操作。请稍后再试。':'本次建镜被拒绝。请核对当前作品与已保存的分镜。')
      }else{
        unknown=true;setOutcome('unknown');setError('暂时无法确认建镜结果。可核对原提交。')
      }
    }finally{
      locked.current=false
      if(live.current){setBusy(false);onPending(unknown)}
    }
  }

  return <Dialog title="从故事板批量建镜" close={close} busy={busy||outcome==='unknown'} error={error}>
    {loading&&<p role="status">正在读取已保存的故事板与镜头表…</p>}
    {graph&&boards.size===0&&<p role="status">当前作品没有可选的已保存故事板分镜。</p>}
    {board&&<>
      <label>来源故事板<select aria-label="来源故事板" disabled={!editable} value={board[0].boardId}
        onChange={event=>{setBoardId(event.currentTarget.value);setSelected(new Set());setFailed('')}}>
        {[...boards].map(([id,sources])=><option key={id} value={id}>{sources[0].boardTitle}</option>)}
      </select></label>
      <p>选取的卡片按故事板原顺序追加为镜头草稿。时长待定，已有镜头保留。</p>
      <div className="sh-assembly-select">
        <span role="status">已选 {batch.length} 张分镜</span>
        <button type="button" disabled={!editable || !rows.some(row=>!row.existing&&!row.problem)}
          onClick={()=>setSelected(new Set(rows.filter(row=>!row.existing&&!row.problem).map(row=>row.source.itemId)))}>
          选择全部未建镜分镜
        </button>
      </div>
      <ol className="sh-assembly-cards" aria-label="分镜建镜预览">
        {rows.map(({source,visual,existing,nodeTitle,imageTitle,problem})=><li key={source.itemId} data-failed={failed===source.itemId}>
          <label><input type="checkbox" checked={selected.has(source.itemId)} disabled={!editable||!!problem}
            aria-label={(existing?'再建一条镜头 · ':'选择分镜 · ')+source.title}
            onChange={event=>select(source.itemId,event.currentTarget.checked)}/><strong>{source.title}</strong></label>
          {!!existing&&<p>已关联 {existing} 条镜头，默认跳过。{!problem&&'勾选此卡片将另建一条草稿。'}</p>}
          <p className="sh-assembly-visual">{visual||'画面内容未填写'}</p>
          <dl><dt>作品节点</dt><dd>{nodeTitle}</dd><dt>固定图片</dt><dd>{imageTitle}</dd></dl>
          {problem&&<p className="sh-assembly-problem">{problem}</p>}
        </li>)}
      </ol>
    </>}
    <div className="actions">
      {outcome==='unknown'?<>
        <button type="button" disabled={busy} onClick={onReload}>返回并读取镜头表</button>
        <button type="button" className="primary" disabled={busy} onClick={()=>void submit(true)}>核对原提交</button>
      </>:<>
        <button type="button" disabled={busy} onClick={close}>返回镜头表</button>
        <button type="button" disabled={loading||busy} onClick={()=>setAttempt(value=>value+1)}>读取最新故事板</button>
        <button type="button" className="primary" disabled={!editable || !batch.length} onClick={()=>void submit()}>
          确认生成镜头草稿
        </button>
      </>}
    </div>
  </Dialog>
}
