import {lazy,Suspense,useEffect,useState} from 'react'
import {checkedOrigin,originCandidates,originNative,originRequest,type OriginInspection} from './origins'
import {relationLabels,type Lineage} from './lineage'
const Compare=lazy(()=>import('../HistoryCompare').then(m=>({default:m.HistoryCompare})))
const reasons={missingEvidence:'此派生没有可核验的精确来源证据。旧记录不会按时间或同名猜测来源。',invalidEvidence:'来源证据不完整、已损坏或归属不一致，精确来源不可用。',budgetExceeded:'来源核验超过读取预算，精确来源不可用；没有截断正文。'}
export function VariantOrigin({lineage,sourceId}:{lineage:Lineage;sourceId:string}){
  const candidates=originCandidates(lineage,sourceId)
  const [choice,choose]=useState(candidates.length===1?0:-1),[attempt,retry]=useState(0),[result,setResult]=useState<OriginInspection>(),[error,setError]=useState(''),[loading,setLoading]=useState(false)
  const candidate=candidates[choice]
  useEffect(()=>{
    let alive=true
    setResult(undefined);setError('');setLoading(!!candidate)
    if(candidate){
      const request=originRequest(lineage,sourceId,candidate.targetVariantId,candidate.relationType)
      const sourceNode=lineage.entries.get(sourceId)!.variant!.nodeId
      void originNative.read(request).then(value=>{if(alive)setResult(checkedOrigin(value,request,sourceNode))}).catch(reason=>{
        if(alive)setError(String(reason).includes('REVISION_CONFLICT')?'当前稿已变化，请重新核验谱系后再定位来源。':'无法核验精确来源；旧对照已清空，请重试或重新核验谱系。')
      }).finally(()=>{if(alive)setLoading(false)})
    }
    return()=>{alive=false}
  },[lineage,sourceId,candidate,attempt])
  function select(index:number){if(index===choice)return;setResult(undefined);setError('');choose(index)}
  const proof=result?.status==='verified'?result.proof:undefined
  return <section className="variant-origin" aria-label="精确派生来源">
    <p>选择具体派生边。核验通过后，左侧是派生发生时明确记录的来源快照，右侧是当前已保存稿。</p>
    <div className="origin-choices">{candidates.map((edge,i)=><button key={edge.targetVariantId+edge.relationType} aria-pressed={choice===i} onClick={()=>select(i)}>{lineage.entries.get(sourceId)!.name} → {relationLabels[edge.relationType]} → {lineage.entries.get(edge.targetVariantId)!.name} 时的来源</button>)}</div>
    {!candidates.length&&<p>没有可核验的小说派生边；引用、平行关系和不可读端点不提供精确来源。</p>}
    {candidate&&<button disabled={loading} onClick={()=>{setResult(undefined);setError('');setLoading(true);retry(v=>v+1)}}>重新核验来源</button>}
    {loading&&<p role="status">正在核验派生回执、快照和物理关系…</p>}
    {error&&<p role="alert">{error}</p>}
    {result?.status==='unavailable'&&<p role="status">精确来源不可用：{reasons[result.reason]}</p>}
    {proof&&<>
      <p className="origin-verified">已核验：派生到「{proof.derivedName}」时的来源 · 历史第 {proof.source.number} 条 · 来源修订 {proof.source.snapshot.revision} / 正文 {proof.source.snapshot.blockRevision}</p>
      <details><summary>核验依据</summary><dl><dt>来源变体</dt><dd>{proof.source.snapshot.id}</dd><dt>来源历史</dt><dd>{proof.source.id}</dd><dt>来源正文块</dt><dd>{proof.source.snapshot.blockId}</dd><dt>派生初稿历史</dt><dd>{proof.initialHistoryId}</dd><dt>命令回执</dt><dd>{proof.commandId}</dd><dt>来源快照 SHA-256</dt><dd>{proof.sourceSnapshotHash}</dd><dt>来源正文 SHA-256</dt><dd>{proof.sourceTextHash}</dd></dl></details>
      <Suspense fallback={<p role="status">正在准备差异对照…</p>}><Compare left={proof.source.snapshot.text} right={proof.current.text} leftLabel={`派生时来源：${proof.source.snapshot.name}`} rightLabel={`当前已保存稿：${proof.current.name}`}/></Suspense>
    </>}
  </section>
}
