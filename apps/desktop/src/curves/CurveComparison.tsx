import {useEffect,useId,useLayoutEffect,useRef,useState} from 'react'
import {curveApi,curveError,type CurveSample,type CurveSeries,type CurveView} from './curveApi'
import {CurveChart} from './CurveChart'
import {curveNumber} from './geometry'
import {candidateReasons,comparisonNodes,definitionAt,differences,effectiveLabel,sampleAt,scope,seriesAt,unavailable} from './comparison'

export function CurveComparison({view,parentId,seriesId,nodeId,onCurrent,onLocate,close}:{view:CurveView;parentId:string;seriesId:string;nodeId?:string;onCurrent:(view:CurveView)=>void;onLocate:(seriesId:string,nodeId:string)=>void;close:()=>void}){
  const dialog=useRef<HTMLDialogElement>(null),title=useId(),epoch=useRef(0),mounted=useRef(false)
  const {projectId,documentId,workId}=view
  const [current,setCurrent]=useState(view),[historical,setHistorical]=useState<CurveView>(),[historyId,setHistory]=useState('')
  const [ids,setIds]=useState<string[]>([seriesId]),[node,setNode]=useState(nodeId??''),[busy,setBusy]=useState(false),[error,setError]=useState(''),[attempt,refresh]=useState(0)
  useLayoutEffect(()=>{mounted.current=true;dialog.current!.showModal();dialog.current!.querySelector<HTMLElement>('button,select')?.focus();return()=>{mounted.current=false;++epoch.current;dialog.current?.close()}},[])
  useEffect(()=>{
    const t=++epoch.current;setBusy(true);setError('');setHistorical(undefined)
    void curveApi.read(projectId,documentId,workId).then(async fresh=>{
      scope(fresh,projectId,workId,documentId)
      const entry=historyId?fresh.history.find(h=>h.id===historyId):undefined
      if(historyId&&!entry)throw Error('所选历史记录已不可用，请重新选择。')
      const old=entry?scope(await curveApi.history(projectId,documentId,workId,entry.id),projectId,workId):undefined
      if(old&&old.revision!==entry?.revision)throw Error('历史记录修订不一致，已停止对读。')
      if(t!==epoch.current)return
      setCurrent(fresh);setHistorical(old);onCurrent(fresh)
      setNode(prev=>prev||comparisonNodes(fresh,old,parentId)[0]?.id||'')
    }).catch(e=>{if(t===epoch.current)setError(curveError(e))}).finally(()=>{if(t===epoch.current)setBusy(false)})
    return()=>{++epoch.current}
  },[projectId,documentId,workId,parentId,historyId,attempt])
  const options=[...current.series.filter(s=>s.parentNodeId===parentId),...(historical?.series.filter(s=>s.parentNodeId===parentId&&!current.series.some(n=>n.id===s.id))??[])]
  const selected=[...new Set(ids.filter(id=>options.some(s=>s.id===id)))].slice(0,4),nodes=comparisonNodes(current,historical,parentId),position=nodes.findIndex(n=>n.id===node)
  async function locate(series:CurveSeries){
    if(busy||!sampleAt(current,series,node))return
    const t=++epoch.current;setBusy(true);setError('')
    try{
      const fresh=scope(await curveApi.read(projectId,documentId,workId),projectId,workId,documentId)
      if(t!==epoch.current||!mounted.current)return
      if(fresh.revision!==current.revision||fresh.structureRevision!==current.structureRevision){setCurrent(fresh);onCurrent(fresh);throw Error('曲线或骨架已变化。请复核当前记录后重新定位。')}
      const exact=seriesAt(fresh,parentId,series.id)
      if(!sampleAt(fresh,exact,node))throw Error('原采样已不在该系列中，未定位到其他节点。')
      onCurrent(fresh);onLocate(series.id,node)
    }catch(e){if(t===epoch.current)setError(curveError(e))}
    finally{if(t===epoch.current&&mounted.current)setBusy(false)}
  }
  function sample(view:CurveView,series:CurveSeries|undefined,entry:CurveSample|undefined,label:string){
    const point=entry?.point
    return <section aria-label={label}><h5>{label}</h5>{!entry?<p>{unavailable(view,series,node)}</p>:<>
      <p>节点：{entry.title} · 次序 {entry.order+1}</p>
      <p>{effectiveLabel(entry)}{point?.locked?' · 人工锁定':''} · {point&&!entry.trusted?'已存值（未通过核验）':'有效值'} <strong title={point?String(point.value):undefined}>{point?curveNumber(point.value):'—'}</strong></p>
      {point&&<><p>权重 {curveNumber(point.weight)} · {point.isTurningPoint?'作者标记转折':'未标记转折'}</p>{point.annotation&&<p>批注：{point.annotation}</p>}
        {point.derivedValue!==null&&<p title={String(point.derivedValue)}>自动候选 {curveNumber(point.derivedValue)} · {entry.candidateTrusted?'来源已核验':'来源失效'}</p>}
        {(point.derivedValue!==null&&!entry.candidateTrusted||point.sourceType==='derived'&&!entry.trusted)&&<ul>{candidateReasons(view,point).map(reason=><li key={reason}>{reason}</li>)}</ul>}
        {point.sourceType!=='derived'&&point.derivedValue!==null&&!entry.candidateTrusted&&<p>自动候选失效不撤销作者保存的有效评分。</p>}
        <details><summary>采样标识与精确数值</summary><p>评分 {point.id} · 修订 {point.revision}</p><p>保存的评分 {String(point.value)}{point.derivedValue!==null?` · 自动候选 ${String(point.derivedValue)}`:''}</p></details>
      </>}
    </>}</section>
  }
  return <dialog ref={dialog} className="curve-history curve-comparison" aria-labelledby={title} onCancel={e=>{e.preventDefault();close()}}>
    <header><h3 id={title}>跨指标对读与历史复核</h3><button onClick={close}>关闭对读</button></header>
    <p>各指标保留独立量表，只按同父级的真实节点对读，不混合单位、不评判优劣。历史图使用当时次序；节点同名也按 ID 区分。</p>
    <p>父级：{current.nodes.find(n=>n.id===parentId)?.title??historical?.nodes.find(n=>n.id===parentId)?.title??'原父级已不在当前快照'} · <code>{parentId}</code></p>
    <p>当前读取：曲线 r{current.revision} · 骨架 r{current.structureRevision}{historical&&`；历史：曲线 r${historical.revision} · 骨架 r${historical.structureRevision}`}</p>
    <button disabled={busy} onClick={()=>refresh(n=>n+1)}>复核当前记录</button>
    <label>历史参照<select aria-label="对读历史参照" value={historyId} disabled={busy} onChange={e=>setHistory(e.target.value)}><option value="">仅当前记录</option>{current.history.map(h=><option key={h.id} value={h.id}>r{h.revision} · {h.name} · {new Date(h.createdAt).toLocaleString()}</option>)}</select></label>
    {busy&&<p role="status">正在读取并核验曲线…</p>}{error&&<p role="alert">{error}</p>}
    <fieldset disabled={busy}><legend>同父级对读系列（最多 4 条）</legend>{options.map(s=>{const d=definitionAt(current,current.series.find(n=>n.id===s.id))??definitionAt(historical,s);return <label key={s.id}><input type="checkbox" aria-label={`对读系列：${d?.name??'历史指标'} · ${s.name} · ${s.id}`} checked={selected.includes(s.id)} disabled={!selected.includes(s.id)&&selected.length>=4} onChange={e=>setIds(e.target.checked?[...selected,s.id]:selected.filter(id=>id!==s.id))}/>{d?.name??'历史指标'} · {s.name}<small> · {s.id.slice(0,8)}</small></label>})}</fieldset>
    {!busy&&ids.some(id=>!options.some(s=>s.id===id))&&<p role="status">先前选择的系列已不在本次读取范围：{ids.filter(id=>!options.some(s=>s.id===id)).join('、')}。可选择历史参照核对，不会自动替换为同名系列。</p>}
    <div className="curve-comparison-cursor"><button disabled={busy||position<=0} onClick={()=>setNode(nodes[position-1].id)}>上一采样节点</button><label>共同采样节点<select aria-label="共同采样节点" value={node} disabled={busy} onChange={e=>setNode(e.target.value)}>{node&&position<0&&<option value={node}>原采样已不在本次序列 · {node.slice(0,8)}</option>}{nodes.map((n,i)=><option key={n.id} value={n.id}>{i+1} · {n.title} · {n.id.slice(0,8)}</option>)}</select></label><button disabled={busy||position<0||position>=nodes.length-1} onClick={()=>setNode(nodes[position+1].id)}>下一采样节点</button></div>
    {node&&position<0&&!busy&&<p role="status">原采样已不在本次读取序列，仍保留其标识。可选择历史参照核对，或明确选择另一个节点。</p>}
    {!nodes.length&&<p>当前父级没有可对读的采样节点。</p>}{!selected.length&&<p>选择同父级的系列开始对读。</p>}
    <div aria-busy={busy} className="curve-comparison-cards">{!busy&&!error&&selected.map(id=>{
      const s=seriesAt(current,parentId,id),old=seriesAt(historical,parentId,id),d=definitionAt(current,s),oldD=definitionAt(historical,old)
      const nowSample=sampleAt(current,s,node),oldSample=sampleAt(historical,old,node),diff=historical?differences(oldSample,nowSample,oldD,d):undefined
      return <article key={id} data-comparison-series={id} data-comparison-node={node}><h4>{d?.name??oldD?.name} · {s?.name??old?.name}</h4>
        <p>{nowSample?.title??oldSample?.title??'所选节点'} · <code>{node}</code></p>
        {d&&<details><summary>当前指标定义</summary><p>{d.metricType} · 量表 r{d.revision} · {curveNumber(d.scaleMin)}—{curveNumber(d.scaleMax)}</p><p>作者方向设定：{{higher:'向高值',lower:'向低值',neutral:'中性'}[d.direction]} · 聚合：{{mean:'算术均值',weighted_mean:'加权均值',min:'最小值',max:'最大值'}[d.aggregationMethod]}</p><p>{d.description||'未填写量表说明'}</p></details>}
        {s&&d&&<CurveChart series={s} definition={d} analysis={current.analysis.find(a=>a.seriesId===id)!} highlightNodeId={node}/>}
        {sample(current,s,nowSample,'当前评分')}
        {historical&&<><p>历史量表：{oldD?.name??'未登记'} · r{oldD?.revision??'—'} · {curveNumber(oldD?.scaleMin)}—{curveNumber(oldD?.scaleMax)}；当前量表：r{d?.revision??'—'} · {curveNumber(d?.scaleMin)}—{curveNumber(d?.scaleMax)}</p>
          {oldD&&<details><summary>当时指标定义</summary><p>{oldD.metricType} · 量表 r{oldD.revision}</p><p>作者方向设定：{{higher:'向高值',lower:'向低值',neutral:'中性'}[oldD.direction]} · 聚合：{{mean:'算术均值',weighted_mean:'加权均值',min:'最小值',max:'最大值'}[oldD.aggregationMethod]}</p><p>{oldD.description||'未填写量表说明'}</p></details>}
          {old&&oldD&&<CurveChart series={old} definition={oldD} analysis={historical.analysis.find(a=>a.seriesId===id)!} highlightNodeId={node}/>}
          {sample(historical,old,oldSample,'当时评分（非当前证据）')}
          <section aria-label="历史当前差异"><h5>历史当前差异</h5><ul>{diff?.changes.map(change=><li key={change}>{change}</li>)}</ul><p>同量表可信数值差（当前 − 当时）：<strong>{curveNumber(diff?.delta)}</strong></p></section>
        </>}
        <button disabled={!nowSample} onClick={()=>void locate(s!)}>在评分与证据中定位此节点</button>
      </article>
    })}</div>
  </dialog>
}
