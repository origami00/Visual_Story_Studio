import { lazy,Suspense,useEffect,useMemo,useRef,useState } from 'react'
import { Dialog } from '../UI'
import { explain,native } from '../native'
import { applyEditorChange,editorText } from '../lineEndings'
import { MergeSession,pageBoundaries } from './session'
import { mergeNative,type MergeSource,type MergeTarget,type Outcome,type Selection,type SourcePage } from './native'
import './merge.css'
const HistoryPackDialog=lazy(()=>import('../historyPack/HistoryPackDialog').then(m=>({default:m.HistoryPackDialog})))
function PagedText({text,label}:{text:string;label:string}){
 const bounds=useMemo(()=>pageBoundaries(text),[text]);const[page,setPage]=useState(0)
 const current=Math.min(page,Math.max(0,bounds.length-2))
 useEffect(()=>setPage(0),[text])
 return <div className="merge-text"><pre aria-label={label}>{text.slice(bounds[current],bounds[current+1])||'（空白）'}</pre>
 {bounds.length>2&&<div><button disabled={current===0} onClick={()=>setPage(v=>v-1)}>上一页</button><span>{current+1} / {bounds.length-1}</span><button disabled={current>=bounds.length-2} onClick={()=>setPage(v=>v+1)}>下一页</button></div>}</div>
}
const sourceId=(reference:MergeSource)=>reference.historyId
export function AdvancedMergeStudio({projectId,target,title,closeRequest,onFinished}:{projectId:string;target:MergeTarget;title:string;closeRequest:number;onFinished:(outcome:Outcome,committed:boolean)=>Promise<void>}){
 const [historyOpen,setHistoryOpen]=useState(false)
 const archiveTarget=useMemo(()=>target.kind==='novel'?{kind:'novel' as const,workId:target.workId,documentId:target.documentId}:{kind:'variant' as const,workId:target.workId,nodeId:target.nodeId,variantId:target.variantId},[target])
 const [baseVariant,setBaseVariant]=useState(target.kind==='variant'?target.variantId:'')
 const [incomingVariant,setIncomingVariant]=useState(baseVariant)
 const [basePage,setBasePage]=useState<SourcePage>()
 const [incomingPage,setIncomingPage]=useState<SourcePage>()
 const [base,selectBase]=useState<MergeSource>()
 const [incoming,selectIncoming]=useState<MergeSource>()
 const [model,setModel]=useState<MergeSession>()
 const [,update]=useState(0)
 const [busy,setBusy]=useState(false)
 const active=useRef(false)
 const [error,setError]=useState('')
 const [accepted,setAccepted]=useState(false)
 const [composing,setComposing]=useState(false)
 const [confirm,setConfirm]=useState<'close'|'reset'>()
 const lastClose=useRef(closeRequest)
 const queuedClose=useRef(false)
 const frozen=busy||composing||!!model?.frozen
 async function run(action:()=>Promise<void>){if(active.current||composing)return;active.current=true;setBusy(true);setError('');try{await action()}catch(reason){setError(explain(reason))}finally{active.current=false;setBusy(false);update(v=>v+1)}}
 useEffect(()=>{
  if(historyOpen){lastClose.current=closeRequest;return}
  if(lastClose.current!==closeRequest){lastClose.current=closeRequest;queuedClose.current=true}
  if(queuedClose.current&&!busy&&!composing){queuedClose.current=false;setConfirm('close')}
 },[closeRequest,busy,composing,historyOpen])
 useEffect(()=>{
  let alive=true;setError('');selectBase(undefined)
  void mergeNative.sources({projectId,target,sourceVariantId:target.kind==='variant'?baseVariant:null,beforeNumber:null}).then(page=>{if(alive){setBasePage(page);selectBase(page.options.at(-1)?.reference)}},reason=>{if(alive)setError(explain(reason))})
  return()=>{alive=false}
 },[projectId,target,baseVariant])
 useEffect(()=>{
  let alive=true;setError('');selectIncoming(undefined)
  void mergeNative.sources({projectId,target,sourceVariantId:target.kind==='variant'?incomingVariant:null,beforeNumber:null}).then(page=>{if(alive){setIncomingPage(page);selectIncoming(page.options[0]?.reference)}},reason=>{if(alive)setError(explain(reason))})
  return()=>{alive=false}
 },[projectId,target,incomingVariant])
 function mutate(action:()=>void){try{action();setAccepted(false);setError('');update(v=>v+1)}catch(reason){setError(explain(reason))}}
 async function createPlan(){
  if(!base||!incoming)return
  const selection:Selection={projectId,target,base,incoming}
  const plan=await mergeNative.preview(selection)
  setModel(new MergeSession(plan,selection,mergeNative,()=>crypto.randomUUID()));setAccepted(false)
 }
 async function more(which:'base'|'incoming'){
  const page=which==='base'?basePage:incomingPage;if(!page?.nextBefore)return
  const next=await mergeNative.sources({projectId,target,sourceVariantId:target.kind==='variant'?(which==='base'?baseVariant:incomingVariant):null,beforeNumber:page.nextBefore})
  const merged={...next,options:[...page.options,...next.options]}
  if(which==='base')setBasePage(merged);else setIncomingPage(merged)
 }
 async function exportDraft(){await native.export(title+' · 合并草案',model?.exportDraft()??JSON.stringify({projectId,target,base,incoming},null,2))}
 async function leave(){
  const outcome=model?await model.freshCurrent():await mergeNative.current(projectId,target)
  await onFinished(outcome,false)
 }
 const selectedChoices=new Map(model?.choices.map(c=>[c.id,c]))
 return <section className="merge-studio" onPointerDownCapture={e=>{if(composing&&(e.target as HTMLElement).closest('button,select,summary,input[type="checkbox"]')){e.preventDefault();e.stopPropagation()}}} onClickCapture={e=>{if(composing&&(e.target as HTMLElement).closest('button,select,summary,input[type="checkbox"]')){e.preventDefault();e.stopPropagation()}}} onCompositionStart={()=>setComposing(true)} onCompositionEnd={()=>setComposing(false)} onKeyDown={e=>{if(e.ctrlKey&&e.code==='KeyW'){e.preventDefault();queuedClose.current=true;if(!busy&&!composing){queuedClose.current=false;setConfirm('close')}}}}>
  <header className="variant-header"><strong>{title} · 三方合并</strong><span className="spacer"/><button disabled={frozen} onClick={()=>setHistoryOpen(true)}>历史归档副本</button><button disabled={busy||composing} onClick={()=>setConfirm('close')}>返回文稿</button></header>
  <div className="merge-scroll scroll">
   <p>选择共同基线和输入版本，核对现稿后逐段解决冲突。保存会追加新历史。</p>
   <div className="merge-sources">
    <section><h2>共同基线</h2>
     {target.kind==='variant'&&<label>基线变体<select aria-label="基线变体" value={baseVariant} disabled={!!model||busy} onChange={e=>setBaseVariant(e.target.value)}>{basePage?.variants.map(v=><option key={v.id} value={v.id}>{v.name}</option>)}</select></label>}
     <label>基线记录<select aria-label="共同基线记录" value={base?sourceId(base):''} disabled={!!model||busy} onChange={e=>selectBase(basePage?.options.find(o=>sourceId(o.reference)===e.target.value)?.reference)}>{basePage?.options.map(o=><option key={sourceId(o.reference)} value={sourceId(o.reference)}>{o.label}</option>)}</select></label>
     {basePage?.nextBefore&&<button disabled={!!model||busy} onClick={()=>void run(()=>more('base'))}>加载更早基线</button>}
    </section>
    <section><h2>输入版本</h2>
     {target.kind==='variant'&&<label>输入变体<select aria-label="输入变体" value={incomingVariant} disabled={!!model||busy} onChange={e=>setIncomingVariant(e.target.value)}>{incomingPage?.variants.map(v=><option key={v.id} value={v.id}>{v.name}</option>)}</select></label>}
     <label>输入记录<select aria-label="输入版本记录" value={incoming?sourceId(incoming):''} disabled={!!model||busy} onChange={e=>selectIncoming(incomingPage?.options.find(o=>sourceId(o.reference)===e.target.value)?.reference)}>{incomingPage?.options.map(o=><option key={sourceId(o.reference)} value={sourceId(o.reference)}>{o.label}</option>)}</select></label>
     {incomingPage?.nextBefore&&<button disabled={!!model||busy} onClick={()=>void run(()=>more('incoming'))}>加载更早输入</button>}
    </section>
   </div>
   {!basePage?.options.length&&<p>需要可信的历史检查点。可先返回文稿创建命名版本。</p>}
   {!model?<button disabled={busy||composing||!base||!incoming} className="primary" onClick={()=>void run(createPlan)}>生成三方合并计划</button>:<>
    <div className="merge-lineage"><dl><dt>共同基线</dt><dd>{model.plan.base.label}</dd><dt>当前稿件</dt><dd>{model.plan.current.label}</dd><dt>输入版本</dt><dd>{model.plan.incoming.label}</dd></dl><p>{model.plan.lineageNote}</p>
     <label><input type="checkbox" checked={model.lineageConfirmed} disabled={frozen} onChange={e=>mutate(()=>model.confirmLineage(e.target.checked))}/>我已确认所选共同基线与派生关系</label>
     <button disabled={frozen} onClick={()=>setConfirm('reset')}>重新选择来源</button>
    </div>
    {model.plan.merge.coarse&&<p className="merge-budget">部分片段按完整段落处理，请逐段核对冲突。全部原文均可分页查看。</p>}
    <p>冲突 {model.plan.merge.conflicts} 处，待解决 {model.unresolved} 处。</p>
    <div className="merge-segments">{model.plan.merge.segments.map((segment,index)=>segment.kind==='text'?<details key={index}><summary>已组合片段 {index+1}</summary><PagedText text={segment.text} label={'已组合片段 '+(index+1)}/></details>:<section className="merge-conflict" key={segment.id} aria-label={'合并冲突 '+segment.id}>
     <h3>冲突 {segment.id.replace('conflict-','')}</h3>
     <div className="merge-three">{([['base','共同基线',segment.base],['left','当前稿件',segment.left],['right','输入版本',segment.right]] as const).map(([pick,label,text])=><div key={pick}><h4>{label}</h4><PagedText text={text} label={label+' · '+segment.id}/><button disabled={frozen} aria-pressed={selectedChoices.get(segment.id)?.pick===pick} onClick={()=>mutate(()=>model.choose({id:segment.id,pick,text:null}))}>采用{label}</button></div>)}</div>
     <button disabled={frozen||segment.left.length>256_000} aria-pressed={selectedChoices.get(segment.id)?.pick==='custom'} onClick={()=>mutate(()=>model.choose({id:segment.id,pick:'custom',text:segment.left}))}>自定此段</button>
     {segment.left.length>256_000&&<p>此段超过交互编辑预算，可选择完整一侧或另存草案后处理。</p>}
     {selectedChoices.get(segment.id)?.pick==='custom'&&<textarea aria-label={'自定冲突 '+segment.id} value={editorText(selectedChoices.get(segment.id)!.text!)} readOnly={busy||model.frozen} onChange={e=>{const value=e.currentTarget.value;const before=selectedChoices.get(segment.id)!.text!;mutate(()=>model.choose({id:segment.id,pick:'custom',text:applyEditorChange(before,value)}))}}/>}
    </section>)}</div>
    <button disabled={frozen||!model.lineageConfirmed||model.unresolved>0} className="primary" onClick={()=>void run(async()=>{await model.prepareReview();setAccepted(false)})}>预览完整合并结果</button>
    {model.review&&<section className="merge-review"><h2>保存前预览</h2><PagedText text={model.review.text} label="完整合并结果"/>
     <label><input type="checkbox" checked={accepted} disabled={busy||model.pending||model.committed} onChange={e=>setAccepted(e.target.checked)}/>我已核对预览结果，保存为新历史</label>
     <button disabled={busy||composing||!accepted} className="primary" onClick={()=>void run(async()=>{const outcome=await model.commit(accepted);await onFinished(outcome,true)})}>{model.pending?'重试未确认保存':model.committed?'重试完成保存':'追加保存合并结果'}</button>
    </section>}
   </>}
  </div>
  {error&&<p className="variant-error" role="alert">{error}</p>}
  <footer><span>{busy?'正在处理…':model?.pending?'保存结果尚待确认':model?.committed?'合并已保存':model?.review?'结果已预览':'选择与预览尚未保存'}</span><span className="spacer"/><button disabled={busy||composing} onClick={()=>void run(exportDraft)}>另存合并草案</button></footer>
  {historyOpen&&<Suspense fallback={<p role="status">正在载入历史归档工具…</p>}><HistoryPackDialog projectId={projectId} target={archiveTarget} closeRequest={closeRequest} onClose={requested=>{setHistoryOpen(false);if(requested)setConfirm('close')}}/></Suspense>}
  {confirm&&<Dialog title={confirm==='reset'?'重新选择合并来源':'退出本次合并'} busy={busy||composing} error={error} close={()=>setConfirm(undefined)}>
   <p>{model?.pending?'上次保存结果还没有确认。可重试原保存，或重新读取磁盘现稿后退出。':'本次冲突选择尚未提交，可先另存合并草案。'}</p>
   <div className="actions"><button disabled={busy||composing} onClick={()=>void run(exportDraft)}>另存合并草案</button><button data-initial disabled={busy} onClick={()=>setConfirm(undefined)}>继续解决</button>
    <button className="danger" disabled={busy||composing} onClick={()=>{if(confirm==='reset'){setModel(undefined);setAccepted(false);setConfirm(undefined)}else void run(leave)}}>{confirm==='reset'?'确认清除选择':'确认退出并重读现稿'}</button></div>
  </Dialog>}
 </section>
}
