import { useEffect,useId,useLayoutEffect,useMemo,useRef,useState } from 'react'
import { applyEditorChange,editorText } from '../lineEndings'
import { curveApi,curveError,type CurveAction,type CurveSample,type CurveView,type SampleInput } from './curveApi'
import { CurveEvidence, type OpenCurveEvidence, type CurveOrigin } from './CurveEvidence'
import { DefinitionForm,SeriesForm } from './CurveForms'
import { curveNumber,orderedCurveParents } from './geometry'
import { CurveHistory } from './CurveHistory'
import { CurveComparison } from './CurveComparison'
import '../structure/structure.css'
import './curves.css'

export interface CurveWorkspaceProps {
  projectId:string;documentId:string;workId:string;onClose:()=>void;onDirtyChange:(dirty:boolean)=>void
  evidenceOrigin?:CurveOrigin
  onEvidence?:OpenCurveEvidence
  onOpenNode?:(nodeId:string)=>void
  initialSeriesId?:string;initialNodeId?:string;initialPointId?:string
}
type Draft={value:string;weight:string;locked:boolean;annotation:string;isTurningPoint:boolean}
function draftFor(sample:CurveSample):Draft {const p=sample.point;return {value:p?String(p.value):'',weight:String(p?.weight??1),locked:p?.locked??false,annotation:p?.annotation??'',isTurningPoint:p?.isTurningPoint??false}}

export function CurveWorkspace(props:CurveWorkspaceProps) {
  return <Workspace key={JSON.stringify([props.projectId,props.documentId,props.workId])} {...props}/>
}
function Workspace({projectId,documentId,workId,onClose,onDirtyChange,onOpenNode,onEvidence,evidenceOrigin,initialSeriesId,initialNodeId,initialPointId}:CurveWorkspaceProps) {
  const dialog=useRef<HTMLDialogElement>(null),heading=useRef<HTMLHeadingElement>(null),inFlight=useRef(false),composing=useRef(false),alive=useRef(false)
  const retry=useRef<{signature:string;key:string}|undefined>(undefined),title=useId()
  const [view,setView]=useState<CurveView>(),[load,reload]=useState(0),[busy,setBusy]=useState(false),[error,setError]=useState('')
  const [parentId,setParent]=useState(''),[definitionId,setDefinition]=useState(''),[seriesId,setSeries]=useState(''),[comparisonId,setComparison]=useState('')
  const [form,setForm]=useState<'definition'|'editDefinition'|'series'|'history'|'comparison'>(),[drafts,setDrafts]=useState<Record<string,Draft>>({}),[focusedNode,setFocusedNode]=useState<string>()
  const [sourceChoice,setSource]=useState<Record<string,string>>({}),[discard,setDiscard]=useState(false),[ime,setIme]=useState(false)
  const [comparisonScope,setComparisonScope]=useState<{parentId:string;seriesId:string;nodeId?:string}>(),[focusRequest,setFocusRequest]=useState(0)
  const dirty=Object.keys(drafts).length>0,protectedInput=busy||dirty||ime||!!form&&form!=='history'&&form!=='comparison'
  const changeCallback=useRef(onDirtyChange)
  useLayoutEffect(()=>{changeCallback.current=onDirtyChange},[onDirtyChange])
  useLayoutEffect(()=>{changeCallback.current(protectedInput)},[protectedInput])
  useLayoutEffect(()=>{
    alive.current=true;dialog.current!.showModal();heading.current?.focus()
    return()=>{alive.current=false;changeCallback.current(false);dialog.current?.close()}
  },[])
  useEffect(()=>{
    let current=true;setView(undefined);setError('')
    void curveApi.read(projectId,documentId,workId).then(data=>{
      if(current){checkScope(data)
        const point=!focusedNode&&initialPointId?data.points.find(p=>p.id===initialPointId):undefined
        if(!focusedNode&&initialPointId&&!point)throw new Error('关联采样已不可用，请重新核对曲线。')
        const wantedSeries=focusedNode?seriesId:initialSeriesId??point?.seriesId
        const selected=wantedSeries?data.series.find(s=>s.id===wantedSeries):undefined
        if(wantedSeries&&!selected||point&&selected&&point.seriesId!==selected.id)throw new Error('关联系列已不可用，请重新核对曲线。')
        const nodeId=focusedNode??initialNodeId??point?.nodeId
        if(nodeId&&(!data.nodes.some(n=>n.id===nodeId&&!n.archived)||selected&&nodeId!==selected.parentNodeId&&!data.analysis.find(a=>a.seriesId===selected.id)?.samples.some(n=>n.nodeId===nodeId)))throw new Error('关联节点已不在这条曲线的采样范围。')
        if(selected){setParent(selected.parentNodeId);setDefinition(selected.definitionId);setSeries(selected.id)}
        setView(data)
      }
    }).catch(cause=>{if(current)setError(curveError(cause))})
    return()=>{current=false}
  },[projectId,documentId,workId,load])
  useEffect(()=>{
    if(!view)return;const point=initialPointId?view.points.find(p=>p.id===initialPointId):undefined;const node=focusedNode??initialNodeId??point?.nodeId
    if(node){const row=dialog.current?.querySelector<HTMLElement>('[data-node-id="'+CSS.escape(node)+'"]');row?.scrollIntoView({block:'center'});row?.focus({preventScroll:true})}
  },[view,initialNodeId,initialPointId,focusedNode,form])
  const parents=useMemo(()=>view?orderedCurveParents(view.nodes):[],[view])
  const parent=parents.find(n=>n.id===parentId)??parents[0]
  const definitions=view?.definitions.filter(d=>!d.templateId||d.templateId===view.templateId)??[]
  const definition=definitions.find(d=>d.id===definitionId)??definitions[0]
  const series=view?.series.filter(s=>s.parentNodeId===parent?.id&&s.definitionId===definition?.id)??[]
  const selected=series.find(s=>s.id===seriesId)??series[0]
  const analysis=view?.analysis.find(a=>a.seriesId===selected?.id)
  const compare=series.find(s=>s.id===comparisonId&&s.id!==selected?.id)
  const comparison=view?.analysis.find(a=>a.seriesId===compare?.id)
  const sources=analysis?.samples.map(sample=>{
    const available=view!.series.filter(s=>s.parentNodeId===sample.nodeId&&s.definitionId===selected?.definitionId)
    const id=available.find(s=>s.id===sourceChoice[sample.nodeId])?.id??(available.length===1?available[0].id:'')
    return {sample,available,id}
  })??[]
  const readyToAggregate=sources.length>0&&sources.every(s=>!!s.id)

  function checkScope(data:CurveView) {
    if(data.projectId!==projectId||data.workId!==workId||data.documentId!==documentId||!Number.isSafeInteger(data.revision)||data.revision<0||!Number.isSafeInteger(data.structureRevision)||data.structureRevision<1)
      throw new Error('曲线返回的作品身份或版本不一致，已停止更新。')
  }
  async function commit(action:CurveAction) {
    if(!view||inFlight.current||composing.current)throw new Error('请先完成当前输入或操作。')
    inFlight.current=true;setBusy(true);setError('')
    const signature=JSON.stringify([projectId,documentId,workId,view.revision,view.structureRevision,action])
    if(retry.current?.signature!==signature)retry.current={signature,key:crypto.randomUUID()}
    try {
      const next=await curveApi.edit(projectId,documentId,workId,view.revision,view.structureRevision,retry.current.key,action)
      checkScope(next)
      if(next.revision<=view.revision)throw new Error('未能确认曲线写入后的新版本。当前输入仍保留。')
      if(!alive.current)return
      if(action.kind==='createDefinition')setDefinition(next.definitions.find(d=>!view.definitions.some(old=>old.id===d.id))?.id??'')
      if(action.kind==='createSeries')setSeries(next.series.find(s=>!view.series.some(old=>old.id===s.id))?.id??'')
      setView(next);setDrafts({});setForm(undefined);retry.current=undefined
    }catch(cause){if(alive.current)setError(curveError(cause));throw cause}
    finally{inFlight.current=false;if(alive.current)setBusy(false)}
  }
  function close() {
    if(busy||composing.current||form)return
    if(dirty)setDiscard(true);else onClose()
  }
  function change(sample:CurveSample,patch:Partial<Draft>) {
    const base=draftFor(sample)
    setDrafts(old=>{
      const value={...(old[sample.nodeId]??base),...patch},next={...old}
      if(JSON.stringify(value)===JSON.stringify(base))delete next[sample.nodeId];else next[sample.nodeId]=value
      return next
    })
  }
  function savePoints() {
    if(!selected||!definition||!analysis||!dirty||busy||composing.current)return
    try {
      const points:SampleInput[]=Object.entries(drafts).map(([nodeId,draft])=>{
        const value=Number(draft.value),weight=Number(draft.weight)
        if(!draft.value.trim()||!draft.weight.trim()||!Number.isFinite(value)||!Number.isFinite(weight)||weight<=0||value<definition.scaleMin||value>definition.scaleMax)
          throw new Error('请填写尺度范围内的评分，以及大于零的有限权重。空白评分不会被保存为零。')
        return {nodeId,value,weight,locked:draft.locked,annotation:draft.annotation,isTurningPoint:draft.isTurningPoint}
      })
      void commit({kind:'setPoints',seriesId:selected.id,points}).catch(()=>{})
    }catch(cause){setError(curveError(cause))}
  }
  return <dialog className="curve-workspace" ref={dialog} aria-labelledby={title} onCancel={e=>{if(e.target!==e.currentTarget)return;e.preventDefault();close()}}
    onCompositionStartCapture={()=>{composing.current=true;setIme(true)}} onCompositionEndCapture={()=>{composing.current=false;setIme(false)}}
    onKeyDown={e=>{
      if((e.ctrlKey||e.metaKey)&&!e.altKey&&!e.shiftKey&&e.key.toLowerCase()==='s'){e.preventDefault();e.stopPropagation();if(!e.nativeEvent.isComposing&&!e.repeat)savePoints()}
    }}>
    <header className="curve-header"><div><h2 id={title} tabIndex={-1} ref={heading}>故事曲线</h2><p>{view?.workTitle??'正在读取作品'} · 按真实骨架层级采样</p></div>
      <button type="button" disabled={busy||dirty||!view||!!form} onClick={()=>setForm('history')}>曲线历史</button>
      <button type="button" disabled={protectedInput||!view||!selected||!!form} onClick={()=>{if(parent&&selected){setComparisonScope({parentId:parent.id,seriesId:selected.id,nodeId:focusedNode??initialNodeId});setForm('comparison')}}}>跨指标对读</button>
      <button type="button" disabled={busy||!!form||ime} onClick={close}>关闭</button>
    </header>
    {discard&&<div role="alert" className="curve-alert" key="discard"><span>关闭将丢弃本次未保存的评分，已保存曲线保留。</span>
      <button type="button" onClick={e=>{e.preventDefault();setDiscard(false)}}>继续编辑</button>
      <button type="button" onClick={()=>{changeCallback.current(false);onClose()}}>放弃评分并关闭</button></div>}
    {error&&<div role="alert" className="curve-alert"><span>{error}</span><button type="button" disabled={busy||dirty||!!form} onClick={()=>reload(n=>n+1)}>重新读取</button></div>}
    {!view&&!error&&<p className="curve-empty" role="status">正在读取曲线与真实故事节点…</p>}
    {view&&<>
      <div className="curve-selectors">
        <label>父级故事节点<select aria-label="父级故事节点" value={parent?.id??''} disabled={protectedInput} onChange={e=>{setParent(e.target.value);setSeries('');setComparison('');setSource({});setFocusedNode(undefined)}}>
          {!parents.length&&<option value="">尚无可采样的容器节点</option>}
          {parents.map(n=><option key={n.id} value={n.id}>{'· '.repeat(Math.min(n.levelIndex-1,10))}{n.levelName} · {n.title}</option>)}
        </select></label>
        <label>曲线指标<select aria-label="曲线指标" value={definition?.id??''} disabled={protectedInput} onChange={e=>{setDefinition(e.target.value);setSeries('');setComparison('');setSource({})}}>
          {!definitions.length&&<option value="">尚无指标</option>}{definitions.map(d=><option key={d.id} value={d.id}>{d.name}{d.templateId?' · 当前模板':' · 项目共享'}</option>)}
        </select></label>
        <button type="button" disabled={protectedInput} onClick={()=>setForm('definition')}>新建指标</button>
        <button type="button" disabled={protectedInput||!definition||definition.isSystem} onClick={()=>setForm('editDefinition')}>编辑指标</button>
        {onOpenNode&&parent&&<button type="button" disabled={protectedInput} onClick={()=>onOpenNode(parent.id)}>定位骨架节点</button>}
      </div>
      <main className="curve-content">
        {!parents.length?<p className="curve-empty">先在故事骨架中建立父节点和子节点。各层级可以独立配置指标，无需改变正文顺序。</p>:!definition?<p className="curve-empty">创建一个曲线指标，为真实子节点评分。</p>:<>
          <div className="curve-series-bar"><label>曲线系列<select aria-label="曲线系列" value={selected?.id??''} disabled={protectedInput} onChange={e=>{setSeries(e.target.value);setSource({})}}>
            {!series.length&&<option value="">尚无系列</option>}{series.map(s=><option key={s.id} value={s.id}>{s.name}</option>)}
          </select></label><button type="button" disabled={protectedInput} onClick={()=>setForm('series')}>新建系列</button>
          {selected&&<label>对比走势<select aria-label="对比走势" value={compare?.id??''} disabled={busy} onChange={e=>setComparison(e.target.value)}>
            <option value="">不对比</option>{series.filter(s=>s.id!==selected.id).map(s=><option key={s.id} value={s.id}>{s.name}</option>)}
          </select></label>}</div>
          {selected&&analysis?<>
            <CurveEvidence key={`${selected.id}:${focusRequest}`} view={view} onReload={()=>reload(n=>n+1)} origin={evidenceOrigin?.seriesId===selected.id?evidenceOrigin:undefined} onOpen={onEvidence} locked={protectedInput} initialNodeId={focusedNode??initialNodeId} focusNodeId={focusedNode} definition={definition} series={selected} analysis={analysis} compare={compare} comparison={comparison}/>
            <dl className="curve-stats"><div><dt>可信采样</dt><dd>{analysis.scored} / {analysis.total}</dd></div><div><dt>未评分</dt><dd>{analysis.missing}</dd></div>
              <div><dt>过期派生</dt><dd>{analysis.stale}</dd></div><div><dt>算术均值</dt><dd>{curveNumber(analysis.mean)}</dd></div><div><dt>范围</dt><dd>{curveNumber(analysis.minimum)}—{curveNumber(analysis.maximum)}</dd></div>
              <div><dt>首末可信变化</dt><dd>{curveNumber(analysis.delta)}</dd></div></dl>
            <section aria-label="节点评分" className="curve-samples"><div className="curve-section-title"><h3>直接子节点评分</h3><span>保存为人工评分；自动候选独立保留。</span></div>
              {!analysis.samples.length?<p className="curve-empty">这个父节点尚无活动子节点。</p>:<div className="curve-table-scroll"><table><thead><tr><th>节点</th><th>人工评分</th><th>权重</th><th>锁定</th><th>转折</th><th>自动候选</th><th>批注</th><th/></tr></thead><tbody>
                {analysis.samples.map(sample=>{const draft=drafts[sample.nodeId]??draftFor(sample);const point=sample.point;return <tr key={sample.nodeId} tabIndex={-1} data-node-id={sample.nodeId} data-located={(focusedNode??initialNodeId)===sample.nodeId||!focusedNode&&!!initialPointId&&point?.id===initialPointId}>
                  <th scope="row"><strong>{sample.title}</strong><small>{point?(point.sourceType==='derived'?'自动派生':point.sourceType==='imported'?'导入评分':'人工评分'):'未评分'}{!sample.trusted&&point?' · 已过期':''}</small></th>
                  <td><input aria-label={'评分：'+sample.title} type="number" step="any" min={definition.scaleMin} max={definition.scaleMax} value={draft.value} disabled={busy||discard} onChange={e=>change(sample,{value:e.target.value})}/></td>
                  <td><input aria-label={'权重：'+sample.title} type="number" step="any" min="0" value={draft.weight} disabled={busy||discard} onChange={e=>change(sample,{weight:e.target.value})}/></td>
                  <td><input aria-label={'人工锁定：'+sample.title} type="checkbox" checked={draft.locked} disabled={busy||discard} onChange={e=>change(sample,{locked:e.target.checked})}/></td>
                  <td><input aria-label={'关键转折点：'+sample.title} type="checkbox" checked={draft.isTurningPoint} disabled={busy||discard} onChange={e=>change(sample,{isTurningPoint:e.target.checked})}/></td>
                  <td><b>{curveNumber(point?.derivedValue)}</b>{point?.derivedValue!=null&&<small>{sample.candidateTrusted?'来源已核验':'来源已变化'}</small>}</td>
                  <td><textarea aria-label={'曲线批注：'+sample.title} rows={1} value={editorText(draft.annotation)} disabled={busy||discard} onChange={e=>change(sample,{annotation:applyEditorChange(draft.annotation,e.target.value)})}/></td>
                  <td><button type="button" disabled={protectedInput||!point} onClick={()=>void commit({kind:'removePoint',seriesId:selected.id,nodeId:sample.nodeId}).catch(()=>{})}>移除</button></td>
                </tr>})}
              </tbody></table></div>}
              <div className="curve-actions"><span role="status">{busy?'正在写入曲线…':dirty?'当前评分尚未保存':'已保存评分保留在项目中'}</span>
                <button type="button" disabled={busy||!dirty||ime} onClick={()=>{setDrafts({});setError('')}}>放弃本次评分</button>
                <button type="button" className="primary" disabled={busy||!dirty||ime||discard} onClick={savePoints}>保存评分</button></div>
            </section>
            <details className="curve-aggregate"><summary>从下级曲线更新自动候选</summary><p>每个采样节点选择一条同指标的下级系列。只接受完整、未过期的真实采样；人工评分与锁定值保持原值。</p>
              {sources.map(({sample,available,id})=><label key={sample.nodeId}>{sample.title}<select aria-label={'下级来源：'+sample.title} value={id} disabled={protectedInput} onChange={e=>setSource(old=>({...old,[sample.nodeId]:e.target.value}))}>
                <option value="">{available.length?'选择下级系列':'无可汇总的下级系列'}</option>{available.map(s=><option key={s.id} value={s.id}>{s.name}</option>)}
              </select></label>)}
              <button type="button" disabled={protectedInput||!readyToAggregate} onClick={()=>void commit({kind:'aggregate',seriesId:selected.id,sourceSeriesIds:sources.map(s=>s.id)}).catch(()=>{})}>更新自动候选</button>
            </details>
          </>:<p className="curve-empty">为当前父节点创建系列，即可按其直接子节点记录评分。</p>}
        </>}
      </main>
      <footer className="curve-footer">{parent?`${parent.levelName} · ${parent.title}`:'当前作品'}<span>曲线修订 {view.revision} · 骨架修订 {view.structureRevision}</span></footer>
      {(form==='definition'||form==='editDefinition')&&<DefinitionForm templateId={view.templateId} definition={form==='editDefinition'?definition:undefined} commit={commit} close={()=>setForm(undefined)}/>}
      {form==='series'&&parent&&definition&&<SeriesForm parent={parent} definition={definition} commit={commit} close={()=>setForm(undefined)}/>}
      {form==='history'&&<CurveHistory projectId={projectId} documentId={documentId} workId={workId} view={view} close={()=>setForm(undefined)}/>}
      {form==='comparison'&&comparisonScope&&<CurveComparison view={view} {...comparisonScope} onCurrent={setView} close={()=>setForm(undefined)} onLocate={(id,nodeId)=>{const target=view.series.find(s=>s.id===id);if(!target)return;setParent(target.parentNodeId);setDefinition(target.definitionId);setSeries(id);setFocusedNode(nodeId);setFocusRequest(n=>n+1);setForm(undefined)}}/>}
    </>}
  </dialog>
}
