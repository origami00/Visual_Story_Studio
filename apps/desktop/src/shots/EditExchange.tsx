import {useEffect,useMemo,useRef,useState} from 'react'
import {invoke} from '@tauri-apps/api/core'
import {Dialog} from '../UI'

export interface EditExchangeContext {
  projectId:string;workId:string;documentId:string;shotRevision:number
}
type Rate={numerator:number;denominator:number}
type Row={name:string;startFrame:string|null;endFrame:string|null;inTimecode:string|null;outTimecode:string|null;
  issue:string|null;pins:number;offlinePins:number;uncheckedPins:number}
type Preview={title:string;rate:Rate;clips:Row[];totalFrames:string|null;totalTimecode:string|null;fileName:string|null;seal:string|null}

const rates=[
  [24000,1001,'23.976（24000/1001）'],[24,1,'24'],[25,1,'25'],[30000,1001,'29.97（30000/1001）'],[30,1,'30'],
  [48,1,'48'],[50,1,'50'],[60000,1001,'59.94（60000/1001）'],[60,1,'60'],
] as const

function codeOf(reason:unknown){return reason instanceof Error?reason.message:String(reason)}
function message(code:string){
  switch(code){
    case 'EDIT_EXCHANGE_INVALID':return '请选择有效帧率和非空的已保存镜头表。'
    case 'EDIT_EXCHANGE_BLOCKED':return '请修正标出的镜头时长后重新预览。'
    case 'EDIT_EXCHANGE_LIMIT':return '当前镜头表超出单份剪辑时间线的容量。'
    case 'EDIT_EXCHANGE_IO':return '该位置无法写入，或同名剪辑时间线已存在。可以另选文件夹。'
    case 'REVISION_CONFLICT':return '已保存的镜头表或素材状态发生变化。请重新读取后预览。'
    default:return '无法生成已保存镜头的剪辑时间线。'
  }
}

export function EditExchange({context,onClose,onReload,onPublishing}:{
  context:EditExchangeContext;onClose:()=>void;onReload:()=>void;onPublishing:(active:boolean)=>void
}) {
  const [rate,setRate]=useState(1)
  const [refresh,setRefresh]=useState(0)
  const [preview,setPreview]=useState<Preview>()
  const [loading,setLoading]=useState(true)
  const [writing,setWriting]=useState(false)
  const [error,setError]=useState('')
  const [receipt,setReceipt]=useState('')
  const pending=useRef(false)
  const request=useMemo(()=>{
    const [numerator,denominator]=rates[rate]
    return {...context,rate:{numerator,denominator}}
  },[context,rate])
  useEffect(()=>{
    let live=true
    setLoading(true);setPreview(undefined);setError('');setReceipt('')
    invoke<Preview>('preview_edit_exchange',{request}).then(data=>{
      if(live)setPreview(data)
    }).catch(cause=>{if(live)setError(codeOf(cause))}).finally(()=>{if(live)setLoading(false)})
    return ()=>{live=false}
  },[request,refresh])
  async function publish(){
    if(!preview?.seal||!preview.fileName||loading||pending.current||receipt)return
    pending.current=true;setWriting(true);onPublishing(true);setError('')
    try{
      const name=await invoke<string|null>('publish_edit_exchange',{request,seal:preview.seal})
      if(name!==null){
        if(name!==preview.fileName)throw Error('EDIT_EXCHANGE_IO')
        setReceipt(name)
      }
    }catch(cause){
      const code=codeOf(cause)
      setError(code)
      if(code==='REVISION_CONFLICT'||code==='EDIT_EXCHANGE_BLOCKED')setPreview(undefined)
    }finally{pending.current=false;setWriting(false);onPublishing(false)}
  }

  return <Dialog title="剪辑时间线交换" busy={writing} error={error&&message(error)} close={onClose}>
    <label>剪辑帧率<select aria-label="剪辑帧率" value={rate} disabled={writing}
      onChange={event=>{setPreview(undefined);setRate(Number(event.currentTarget.value))}}>
      {rates.map(([numerator,denominator,label],index)=><option key={numerator+'/'+denominator} value={index}>{label}</option>)}
    </select></label>
    <p>OpenTimelineIO · 单一视频轨。文件保留镜头和素材版本信息，在剪辑软件中需重新连接素材。</p>
    {loading&&<p role="status">正在核对镜头顺序、时长与固定素材…</p>}
    {preview&&<>
      <h3>{preview.title}</h3>
      <p>{preview.clips.length} 个镜头{preview.totalFrames!==null&&' · '+preview.totalFrames+' 帧 · '+preview.totalTimecode}。时码采用非丢帧计数。</p>
      <ul className="sh-exchange-rows" aria-label="时间线预览">{preview.clips.map((row,index)=><li key={index}>
        <strong>{index+1} · {row.name}</strong>{row.inTimecode!==null && <p>{row.inTimecode} → {row.outTimecode??'待定'}
          {row.endFrame!==null&&' · 绝对帧 '+row.startFrame+'–'+row.endFrame}</p>}
        {row.issue&&<p>{row.issue}</p>}
        {!row.pins?<small>未登记素材</small>:<small>{row.pins} 项版本记录{row.offlinePins>0&&' · '+row.offlinePins+' 项失联'}
          {row.uncheckedPins>0&&' · '+row.uncheckedPins+' 项文件存在，哈希待核验'}</small>}
      </li>)}</ul>
    </>}
    {receipt&&<p role="status">已导出剪辑时间线 · {receipt}</p>}
    <div className="actions">
      <button type="button" disabled={writing} onClick={onClose}>返回镜头表</button>
      {error==='REVISION_CONFLICT'&&<button type="button" disabled={writing} onClick={onReload}>读取最新镜头表</button>}
      <button type="button" disabled={loading||writing} onClick={()=>setRefresh(value=>value+1)}>重新核验</button>
      <button type="button" className="primary" disabled={loading||writing||!!receipt||!preview?.seal}
        onClick={()=>void publish()}>选择文件夹并导出 OTIO</button>
    </div>
  </Dialog>
}
