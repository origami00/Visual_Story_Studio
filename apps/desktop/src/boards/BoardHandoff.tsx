import {useEffect,useRef,useState} from 'react'
import {invoke} from '@tauri-apps/api/core'
import {Dialog} from '../UI'

export interface HandoffRequest {
  projectId:string;workId:string;documentId:string;boardId:string;boardRevision:number
}
type Preview = {
  title:string;cards:number;images:number;missing:{card:number;title:string;message:string}[]
  fileName:string|null;seal:string|null
}
function failure(reason:unknown) {
  const code=reason instanceof Error?reason.message:String(reason)
  switch(code){
    case 'REVISION_CONFLICT':return '故事板、镜头表或图片已变化。请重新读取故事板后预览。'
    case 'BOARD_HANDOFF_INVALID':return '请选择有分镜卡片的已保存故事板。'
    case 'BOARD_HANDOFF_MISSING':return '有分镜素材未通过校验。请重新预览并查看缺件。'
    case 'BOARD_HANDOFF_LIMIT':return '当前故事板超出单份图文交付的大小限制。'
    case 'BOARD_HANDOFF_IO':return '文件夹无法接收这份副本，或同名交付单已存在。可另选文件夹。'
    default:return '无法完成图文分镜交付。'
  }
}
export function BoardHandoff({request,onClose,onReload,onPublishing}:{
  request:HandoffRequest;onClose:()=>void;onReload:()=>void;onPublishing:(active:boolean)=>void
}) {
  const [preview,setPreview]=useState<Preview>()
  const [loading,setLoading]=useState(true)
  const [writing,setWriting]=useState(false)
  const [failureText,setFailure]=useState('')
  const [stale,setStale]=useState(false)
  const [receipt,setReceipt]=useState('')
  const [refresh,setRefresh]=useState(0)
  const publishing=useRef(false)
  useEffect(()=>{
    let live=true
    setLoading(true);setPreview(undefined);setFailure('');setStale(false)
    invoke<Preview>('preview_board_handoff',{request}).then(data=>{
      if(live)setPreview(data)
    }).catch(reason=>{
      if(live){
        const code=reason instanceof Error?reason.message:String(reason)
        setFailure(failure(reason));setStale(code==='REVISION_CONFLICT')
      }
    }).finally(()=>{if(live)setLoading(false)})
    return ()=>{live=false}
  },[request,refresh])
  async function publish(){
    if(!preview?.seal||!preview.fileName||publishing.current||receipt)return
    publishing.current=true;setWriting(true);onPublishing(true);setFailure('')
    try{
      const result=await invoke<string|null>('publish_board_handoff',{request,seal:preview.seal})
      if(result!==null){
        if(result!==preview.fileName)throw Error('文件名与核验时的交付单不一致。')
        setReceipt(result)
      }
    }catch(reason){
      setFailure(failure(reason))
      const code=reason instanceof Error?reason.message:String(reason)
      if(['REVISION_CONFLICT','BOARD_HANDOFF_MISSING'].includes(code))setPreview(undefined)
      setStale(code==='REVISION_CONFLICT')
    }finally{publishing.current=false;setWriting(false);onPublishing(false)}
  }
  return <Dialog title="图文分镜交付" busy={writing} error={failureText} close={onClose}>
    {loading&&<p role="status">正在核对已保存的分镜、镜头时码与固定图片…</p>}
    {preview&&<>
      <h3>{preview.title}</h3>
      <p>{preview.cards} 张已保存卡片 · {preview.images} 项图片已核验 · {preview.missing.length} 项缺件</p>
      {!!preview.missing.length&&<ul aria-label="分镜缺件">{preview.missing.map(item=>
        <li key={item.card}>{item.card} · {item.title}　{item.message}</li>)}</ul>}
      {preview.fileName&&<><p>离线 HTML · {preview.fileName}</p><p>可用浏览器打开或打印。</p></>}
    </>}
    {receipt&&<p role="status">已导出图文分镜单 · {receipt}</p>}
    <div className="actions"><button type="button" disabled={writing} onClick={onClose}>返回故事板</button>
      {stale&&<button type="button" disabled={writing} onClick={onReload}>读取最新故事板</button>}
      {!receipt&&<button type="button" disabled={loading||writing} onClick={()=>setRefresh(value=>value+1)}>重新核验</button>}
      <button type="button" className="primary" disabled={loading||writing||!!receipt||!preview?.seal}
        onClick={()=>void publish()}>选择文件夹并导出 HTML</button></div>
  </Dialog>
}
