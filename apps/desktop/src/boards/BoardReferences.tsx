import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { AssetImage } from '../assets/AssetImage'
import { statusNames } from '../assets/display'
import { readBoards, type Board, type BoardGraph } from './model'
import { referenceImages } from './referenceImages'

const PAGE_SIZE=12
interface Props {
  projectId:string
  workId:string
  boardId:string
  onClose:()=>void
  onLocate:(graph:BoardGraph,board:Board,cardId:string)=>void
}

export function BoardReferences({projectId,workId,boardId,onClose,onLocate}:Props) {
  const dialog=useRef<HTMLDialogElement>(null)
  const [snapshot,setSnapshot]=useState<{graph:BoardGraph;board:Board}|null>(null)
  const [error,setError]=useState('')
  const [attempt,reload]=useState(0)
  const [page,setPage]=useState(0)
  const [selected,setSelected]=useState('')
  const entries=useMemo(()=>snapshot?referenceImages(snapshot.board,snapshot.graph):[],[snapshot])
  const current=entries.find(item=>item.key===selected) ?? entries[0]
  const totalPages=Math.ceil(entries.length/PAGE_SIZE)
  const image=current?.image
  const canPreview=image && (image.availability==='available' || image.availability==='unverified')
  useLayoutEffect(()=>{
    const modal=dialog.current!
    modal.showModal()
    return ()=>modal.close()
  },[])
  useEffect(()=>{
    let live=true
    setSnapshot(null);setError('');setPage(0);setSelected('')
    readBoards(projectId,workId,boardId).then(graph=>{
      if(!live)return
      const board=graph.boards.find(item=>item.id===boardId)
      if(!board){setError('当前作品已无法读取这块故事板。');return}
      setSnapshot({graph,board})
    }).catch(reason=>{
      if(!live)return
      const code=reason instanceof Error?reason.message:String(reason)
      setError(code==='BOARD_REFERENCE_LIMIT'?'这块板的参考图超过读取上限。':
        code==='BOARD_SCOPE_INVALID'?'当前作品已无法读取这块故事板。':'无法读取已保存的参考图，请重试。')
    })
    return ()=>{live=false}
  },[projectId,workId,boardId,attempt])
  function turn(next:number) {
    setPage(next);setSelected(entries[next*PAGE_SIZE].key)
  }
  return <dialog className="ev-dialog bd-ref-dialog" aria-label="故事板参考图库" ref={dialog}
    onCancel={event=>{event.preventDefault();event.stopPropagation();onClose()}}
    onKeyDown={event=>event.stopPropagation()}>
    <div className="ev-dialog-head"><h2>故事板参考图库</h2>
      <button type="button" aria-label="关闭参考图库" className="ev-icon-btn" onClick={onClose}><Icon name="close"/></button></div>
    {!snapshot && !error && <p role="status">正在读取已保存的主图和参考图…</p>}
    {error && <p role="alert" className="ev-error">{error}</p>}
    {snapshot && <header className="bd-ref-heading"><h3>{snapshot.board.title}</h3><span>{entries.length} 项图片</span></header>}
    {snapshot && !current && <p>这块已保存的故事板还没有主图或参考图。</p>}
    {current && snapshot && <div className="bd-ref-body">
      <nav className="bd-ref-album" aria-label="参考图片列表">
        <ol start={page*PAGE_SIZE+1}>{entries.slice(page*PAGE_SIZE,(page+1)*PAGE_SIZE).map(entry=>
          <li key={entry.key}><button type="button" className="bd-ref-choice" aria-pressed={entry.key===current.key}
            onClick={()=>setSelected(entry.key)}>
            <span>{entry.cardNumber} · {entry.cardTitle}</span>
            <strong>{entry.image?entry.image.title+' · v'+entry.image.version:'原图片版本不可用'}</strong>
            <small>{entry.primary?'卡片主图':entry.roles[0]?.usageRole}
              {entry.image && entry.image.availability!=='available'?' · '+statusNames[entry.image.availability]:''}</small>
          </button></li>)}</ol>
        {totalPages>1 && <div className="bd-ref-pages"><button type="button" disabled={page===0} onClick={()=>turn(page-1)}>上一页</button>
          <span aria-label="图库页码">{page+1} / {totalPages}</span>
          <button type="button" disabled={page+1>=totalPages} onClick={()=>turn(page+1)}>下一页</button></div>}
      </nav>
      <section className="bd-ref-detail" aria-label="固定图片版本">
        <div className="bd-ref-picture">{canPreview && image?
          <AssetImage projectId={projectId} assetId={current.assetId} versionId={current.versionId}
            refreshKey={attempt} alt={current.cardTitle+' · '+image.title+' · v'+image.version}/>:
          <p>{image?statusNames[image.availability]:'原图片版本不可用'}</p>}</div>
        <div className="bd-ref-meta"><h4>{current.cardNumber} · {current.cardTitle}</h4>
          <button type="button" className="ev-text-action" onClick={()=>onLocate(snapshot.graph,snapshot.board,current.cardId)}>定位卡片</button></div>
        {image && <dl className="bd-ref-source">
          <div><dt>固定版本</dt><dd>v{image.version}</dd></div>
          <div><dt>源文件名</dt><dd>{image.sourceName}</dd></div>
          <div><dt>已登记状态</dt><dd>{statusNames[image.availability]}</dd></div>
        </dl>}
        <ul className="bd-ref-roles" aria-label="图片用途">
          {current.primary && <li>卡片主图</li>}
          {current.roles.map(role=><li key={role.id}><span>{role.usageRole}</span>{role.linkedRevision!==role.boardRevision &&
            <small>关联时为故事板修订 {role.linkedRevision}，当前为 {role.boardRevision}</small>}</li>)}
        </ul>
      </section>
    </div>}
    {(snapshot || error) && <div className="ev-actions">
      <button type="button" onClick={()=>reload(value=>value+1)}>重读参考图</button>
      <button type="button" onClick={onClose}>返回故事板</button></div>}
  </dialog>
}
