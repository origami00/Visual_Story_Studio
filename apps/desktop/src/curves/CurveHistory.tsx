import { useEffect,useId,useLayoutEffect,useRef,useState } from 'react'
import { curveApi,curveError,type CurveView } from './curveApi'
import { CurveChart } from './CurveChart'

export function CurveHistory({projectId,documentId,workId,view,close}:{projectId:string;documentId:string;workId:string;view:CurveView;close:()=>void}) {
  const dialog=useRef<HTMLDialogElement>(null),title=useId()
  const [id,setId]=useState(view.history[0]?.id??''),[snapshot,setSnapshot]=useState<CurveView>(),[seriesId,setSeries]=useState(''),[error,setError]=useState('')
  useLayoutEffect(()=>{dialog.current!.showModal();dialog.current!.querySelector<HTMLElement>('select,button')?.focus();return()=>dialog.current?.close()},[])
  useEffect(()=>{let alive=true;setSnapshot(undefined);setError('');if(id)void curveApi.history(projectId,documentId,workId,id).then(data=>{
    if(data.projectId!==projectId||data.workId!==workId)throw new Error('历史快照不属于当前项目和作品。')
    if(alive)setSnapshot(data)
  }).catch(cause=>{if(alive)setError(curveError(cause))});return()=>{alive=false}},[projectId,documentId,workId,id])
  const series=snapshot?.series.find(s=>s.id===seriesId)??snapshot?.series[0],definition=snapshot?.definitions.find(d=>d.id===series?.definitionId),analysis=snapshot?.analysis.find(a=>a.seriesId===series?.id)
  return <dialog ref={dialog} className="curve-history" aria-labelledby={title} onCancel={e=>{e.preventDefault();close()}}><h3 id={title}>曲线历史 · 只读快照</h3>
    {view.history.length?<label>已保存操作<select aria-label="曲线历史记录" value={id} onChange={e=>setId(e.target.value)}>{view.history.map(entry=><option key={entry.id} value={entry.id}>r{entry.revision} · {entry.name} · {new Date(entry.createdAt).toLocaleString()}</option>)}</select></label>:<p>尚无曲线变更记录。</p>}
    {error&&<p role="alert">{error}</p>}{id&&!snapshot&&!error&&<p role="status">正在核验历史快照…</p>}
    {snapshot&&<><p>按当时的骨架、量表和评分展示，不提供写入凭据。</p><label>历史系列<select aria-label="历史曲线系列" value={series?.id??''} onChange={e=>setSeries(e.target.value)}>{snapshot.series.map(s=><option key={s.id} value={s.id}>{s.name} · {snapshot.nodes.find(n=>n.id===s.parentNodeId)?.title}</option>)}</select></label>
      {series&&definition&&analysis&&<CurveChart series={series} definition={definition} analysis={analysis}/>}</>}
    <button type="button" onClick={close}>关闭曲线历史</button>
  </dialog>
}
