import {lazy,Suspense,useEffect,useRef,useState} from 'react'
import {variantNative} from './native'
import {ancestorForCompare,buildLineage,LineageError,relationLabels,type Lineage,type LineageEntry} from './lineage'
import './lineage.css'
import {VariantOrigin} from './VariantOrigin'
const Compare=lazy(()=>import('../HistoryCompare').then(m=>({default:m.HistoryCompare})))
export function VariantLineage({openedAt,title,projectId,workId,nodeId,variantId,dirty,closeRequest,onClose}:{openedAt:number;title:string;projectId:string;workId:string;nodeId:string;variantId:string;dirty:boolean;closeRequest:number;onClose:(external:boolean)=>void}){
  const [snapshot,setSnapshot]=useState<Lineage>(),[selected,select]=useState(''),[error,setError]=useState(''),[attempt,retry]=useState(0),[loading,setLoading]=useState(true)
  const [exact,setExact]=useState(false)
  const lastClose=useRef(openedAt)
  useEffect(()=>{if(lastClose.current!==closeRequest){lastClose.current=closeRequest;onClose(true)}},[closeRequest,onClose])
  useEffect(()=>{
    let alive=true
    setSnapshot(undefined);select('');setError('');setLoading(true)
    void variantNative.list(projectId,workId).then(catalog=>{
      if(!alive)return
      const next=buildLineage(catalog,projectId,workId,nodeId,variantId)
      setSnapshot(next);select(next.ancestors.find(e=>e.kind==='prose')?.id??'')
    }).catch(reason=>{if(alive)setError(reason instanceof LineageError?reason.message+' 旧目录和旧正文对照已清空。':'无法核验当前谱系，旧目录和旧正文对照已清空。请重新核验或返回编辑。')}).finally(()=>{if(alive)setLoading(false)})
    return()=>{alive=false}
  },[projectId,workId,nodeId,variantId,attempt])
  function reload(){setExact(false);setSnapshot(undefined);select('');setError('');setLoading(true);retry(v=>v+1)}
  const source=snapshot&&selected?ancestorForCompare(snapshot,selected):undefined
  const label=(entry:LineageEntry)=>`${entry.name} · ${entry.nodeTitle}${entry.variant?` · 修订 ${entry.variant.revision} / 正文 ${entry.variant.blockRevision}${entry.variant.reference?' · 引用（只读）':''}`:entry.kind==='screenplay'?' · 剧本（此处不读取正文）':' · 无法读取正文'}`
  const related=snapshot?.relations.filter(r=>r.sourceVariantId===(selected||variantId)||r.targetVariantId===(selected||variantId))??[]
  return <section className="variant-lineage-browser" aria-label="派生谱系与对照" onKeyDown={e=>{
    if(e.key==='Escape'||(e.ctrlKey&&e.code==='KeyW')){e.preventDefault();e.stopPropagation();onClose(false)}
  }}>
    <header><h2>{title} · 派生谱系与对照</h2><button onClick={reload} disabled={loading}>重新核验</button><button onClick={()=>onClose(false)}>返回变体编辑</button></header>
    <p>可比较祖先的当前已保存稿，或核验有明确证据的派生时来源。派生关系本身不能证明精确版本或三方合并的共同基线。</p>
    {dirty&&<p role="status">未保存输入仍保留在编辑器，不参与这次对照。</p>}
    {loading&&<p role="status">正在核验已保存的谱系与正文…</p>}
    {error&&<p role="alert">{error}</p>}
    {snapshot&&<>
      <div aria-current="true" className="lineage-current">当前节点：{label(snapshot.current)} <button aria-pressed={!selected} onClick={()=>{setExact(false);select('')}}>查看当前节点关系</button></div>
      <div className="lineage-navigation"><nav aria-label="多级祖先"><h3>祖先 · 当前已保存稿</h3>
        {!snapshot.ancestors.length&&<p>没有可追溯的派生祖先。引用和平行关系不作为祖先。</p>}
        {snapshot.ancestors.map(entry=><button key={entry.id} disabled={!entry.variant} aria-pressed={selected===entry.id} onClick={()=>{setExact(false);select(entry.id)}}>{entry.depth} 级来源：{label(entry)}</button>)}
      </nav><div aria-label="后续派生"><h3>后续派生</h3>{!snapshot.descendants.length&&<p>尚无后续派生。</p>}{snapshot.descendants.map(entry=><p key={entry.id}>{entry.depth} 级后续：{label(entry)}</p>)}</div></div>
      <div aria-label="所选端点关系">{related.map((r,i)=><p key={i}>{snapshot.entries.get(r.sourceVariantId)!.name} → {relationLabels[r.relationType]} → {snapshot.entries.get(r.targetVariantId)!.name}</p>)}</div>
      {source&&<div className="origin-modes"><button aria-pressed={!exact} onClick={()=>setExact(false)}>比较当前已保存稿</button><button aria-pressed={exact} onClick={()=>setExact(true)}>定位精确派生来源</button></div>}
      {source&&exact&&<VariantOrigin key={selected+':'+attempt} lineage={snapshot} sourceId={selected}/>}
      {source&&!exact&&<Suspense fallback={<p role="status">正在准备差异对照…</p>}><Compare key={selected+':'+attempt} left={source.text} right={snapshot.current.variant.text} leftLabel={`来源已保存稿：${source.name}`} rightLabel={`当前已保存稿：${snapshot.current.name}`}/></Suspense>}
    </>}
  </section>
}
