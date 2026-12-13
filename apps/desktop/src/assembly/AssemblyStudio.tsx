import {lazy,Suspense,useEffect,useMemo,useRef,useState} from 'react'
import {Dialog} from '../UI'
import {ExportDialog} from '../ExportDialog'
import {explain} from '../native'
import {assemblyApi,choose,exportView,move,payload,plan,reapply,type Catalog,type Layout,type Plan,type Version} from './model'
import './assembly.css'

interface Props {
  projectId:string;workId:string;title:string;initial:Catalog;closeRequest:number;onClose:(quit:boolean)=>void
}
const HistoryPack=lazy(()=>import('../historyPack/HistoryPackDialog').then(m=>({default:m.HistoryPackDialog})))
const pageSize=12
export function AssemblyStudio({projectId,workId,title,initial,closeRequest,onClose}:Props){
  const [catalog,setCatalog]=useState(initial)
  const [current,setCurrent]=useState<string|undefined>(initial.documents[0]?.documentId)
  const [draft,setDraft]=useState<Plan>(()=>plan(initial.documents[0]))
  const [filter,setFilter]=useState('')
  const [status,setStatus]=useState('')
  const [error,setError]=useState('')
  const [busy,setBusy]=useState(false)
  const [pending,setPending]=useState<ReturnType<typeof payload>>()
  const [history,setHistory]=useState<Version[]>()
  const [leaving,setLeaving]=useState<{run:()=>void}>()
  const [archiving,setArchiving]=useState(false)
  const [exporting,setExporting]=useState(false)
  const [page,setPage]=useState(0)
  const last=useRef(closeRequest)
  const writing=useRef(false)
  const composing=useRef(false)
  const doc=catalog.documents.find(d=>d.documentId===current)
  const archiveTarget=useMemo(()=>doc?{kind:'assembly' as const,workId,documentId:doc.documentId}:undefined,[workId,doc?.documentId])
  const sources=useMemo(()=>new Map(catalog.sources.map(s=>[s.variant.id,s])),[catalog.sources])
  const dirty=useMemo(()=>JSON.stringify(plan(doc))!==JSON.stringify(draft),[draft,doc])
  const locked=busy||!!pending
  const maxPage=Math.max(0,Math.ceil(draft.rows.length/pageSize)-1)
  const shown=Math.min(page,maxPage)
  const start=shown*pageSize
  const term=filter.trim().toLocaleLowerCase()
  const visible=catalog.sources.filter(s=>(s.nodeTitle+' '+s.variant.name).toLocaleLowerCase().includes(term))
  const duplicates=new Map<string,number>()
  for(const source of catalog.sources){
    const label=source.nodeTitle+' · '+source.variant.name
    duplicates.set(label,(duplicates.get(label)??0)+1)
  }
  function switchTo(layout?:Layout){
    setCurrent(layout?.documentId);setDraft(plan(layout));setPage(0)
    setHistory(undefined);setStatus('');setError('');setLeaving(undefined)
  }
  function edit(values:Partial<Plan>){
    if(locked)return
    setDraft(previous=>({...previous,...values}))
    setHistory(undefined);setStatus('');setError('')
  }
  function guard(run:()=>void){
    if(composing.current||busy||writing.current||exporting){setError('请先完成当前输入或操作。');return}
    if(pending){setError('还不能确认上次保存结果，请先核对保存。');return}
    if(dirty){setLeaving({run});return}
    run()
  }
  useEffect(()=>{
    if(last.current!==closeRequest){
      last.current=closeRequest
      if(!archiving)guard(()=>onClose(true))
    }
  },[closeRequest])
  async function save(){
    if(writing.current||composing.current||busy||!dirty||!draft.title.trim())return
    const request=pending??payload(projectId,workId,doc,draft,catalog.sourceHash,crypto.randomUUID())
    writing.current=true;setBusy(true);setError('');setStatus('')
    try{
      const saved=await assemblyApi.save(request)
      const result=saved.catalog.documents.find(d=>d.documentId===saved.documentId)
      if(!result||result.workId!==workId||result.projectId!==projectId||
        (request.documentId&&request.documentId!==saved.documentId)||
        result.revision<=request.expectedRevision) throw Error('保存回执与当前文档不符。')
      setCatalog(saved.catalog);setPending(undefined);switchTo(result)
      setStatus((saved.replayed?'已核对上次保存，已载入最新编排':'已保存编排')+' · 第 '+result.revision+' 版')
    }catch(e){
      if(typeof e!=='string'||e==='MIGRATION_COMMIT_UNKNOWN'||!!pending){
        setPending(request);setError('无法确认保存结果。请用原请求核对保存，避免重复创建文档。')
      }else setError(explain(e))
    }finally{writing.current=false;setBusy(false)}
  }
  async function readHistory(){
    if(!doc||dirty||locked||writing.current)return
    if(history){setHistory(undefined);return}
    setBusy(true);setError('');setStatus('')
    try{
      const data=await assemblyApi.history(projectId,workId,doc.documentId)
      if(data[0]?.layout.revision!==doc.revision||data[0]?.layout.documentId!==doc.documentId)
        throw Error('文档已变化，请重新打开组稿。')
      setHistory(data)
    }catch(e){setError(explain(e))}
    finally{setBusy(false)}
  }
  function loadVersion(earlier:Layout){
    if(!doc||locked)return
    try{
      edit(reapply(doc,earlier,sources))
      setPage(0);setStatus('已载入第 '+earlier.revision+' 版的编排。核对后保存为新版本，正文仍取当前版本。')
    }catch(e){setError(explain(e))}
  }
  const exportWork=useMemo(()=>doc?exportView(doc,sources):undefined,[doc,sources])
  return <div className="assembly-studio"
    onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}
    onKeyDown={e=>{
      if(e.nativeEvent.isComposing||composing.current||leaving||exporting)return
      if(e.ctrlKey&&e.code==='KeyS'){e.preventDefault();void save()}
      if(e.ctrlKey&&e.code==='KeyW'){e.preventDefault();guard(()=>onClose(false))}
    }}>
    <header className="assembly-bar">
      <button onClick={()=>guard(()=>onClose(false))} disabled={locked}>返回作品</button>
      <strong>跨版本组稿</strong><span title={title}>{title}</span>
      <select aria-label="组稿文档" disabled={locked} value={current??''} onChange={e=>{
        const next=catalog.documents.find(d=>d.documentId===e.target.value)
        guard(()=>switchTo(next))
      }}>
        {!doc&&<option value="">未命名组稿</option>}
        {catalog.documents.map((d,i)=><option key={d.documentId} value={d.documentId}>{i+1} · {d.title}</option>)}
      </select>
      <button onClick={()=>guard(()=>switchTo())} disabled={locked}>新建组稿</button>
      <button disabled={locked||dirty||!doc} onClick={()=>guard(()=>setArchiving(true))}>历史归档副本</button>
      <button onClick={()=>void readHistory()} disabled={locked||dirty||!doc} aria-expanded={!!history}>编排历史</button>
      <button onClick={()=>setExporting(true)} disabled={!doc||locked||dirty||!draft.rows.length}>导出组稿</button>
      <button className="assembly-save" onClick={()=>void save()} disabled={busy||!dirty||!draft.title.trim()}>
        {pending?'核对保存':busy?'处理中…':'保存组稿'}</button>
    </header>
    {(status||error)&&<div className="assembly-note" role={error?'alert':'status'}>{error||status}</div>}
    <div className="assembly-columns">
      <aside aria-label="已保存的正文版本">
        <header><strong>正文来源</strong><small>{visible.length} 份</small></header>
        <input type="search" aria-label="搜索来源" placeholder="按节点或版本名称查找" value={filter} onChange={e=>setFilter(e.target.value)}/>
        <p>可多次引用同一版本。源正文保存后，组稿随之更新。</p>
        {!catalog.sources.length?<p>请先在故事骨架中建立可写节点，再到「文稿」的「正文变体」创建版本。</p>:
          !visible.length?<p>没有匹配的版本</p>:null}
        <div className="assembly-sources">{visible.map(({nodeTitle,variant:v})=>{
          const repeated=(duplicates.get(nodeTitle+' · '+v.name)??0)>1
          return <button key={v.id} disabled={locked} aria-label={'加入 '+nodeTitle+' · '+v.name+(repeated?' · '+v.id.slice(-8):'')}
            onClick={()=>{
              setPage(Math.floor(draft.rows.length/pageSize))
              edit({rows:[...draft.rows,choose(v.id)]})
            }}>
            <strong>{nodeTitle}</strong><span>{v.name}{repeated?' · '+v.id.slice(-8):''}</span>
            <small>{v.isPrimary?'主版本 · ':''}{v.reference?'只读引用 · ':''}修订 {v.revision}</small>
            <p>{v.text.slice(0,85)||'空白正文'}</p><b>＋ 加入</b>
          </button>
        })}</div>
      </aside>
      <section className="assembly-order" aria-label="编排顺序">
        <header><strong>编排顺序</strong><small>{dirty?'未保存':doc?'第 '+doc.revision+' 版':'新文档'}</small></header>
        <label>文档名称<input disabled={locked} value={draft.title} onChange={e=>edit({title:e.target.value})} placeholder="为这份组稿命名"/></label>
        {history&&<section className="assembly-history" aria-label="编排历史">
          <p>载入旧顺序和标题选择。正文仍取相应变体的当前内容。</p>
          {history.map(h=><button key={h.id} disabled={h.layout.revision===doc?.revision}
            onClick={()=>loadVersion(h.layout)}>载入第 {h.layout.revision} 版 · {h.layout.title} · {h.layout.placements.length} 段</button>)}
        </section>}
        <ol>{draft.rows.map((r,i)=>{
          const s=sources.get(r.variantId)!
          const label=s.nodeTitle+' · '+s.variant.name
          return <li key={r.key}>
            <div><span>{String(i+1).padStart(2,'0')}</span><strong>{label}{(duplicates.get(label)??0)>1?' · '+r.variantId.slice(-8):''}</strong></div>
            <div>
              <label><input type="checkbox" checked={r.includeTitle} disabled={locked}
                onChange={()=>edit({rows:draft.rows.map(row=>row.key===r.key?{...r,includeTitle:!r.includeTitle}:row)})}/>显示节点标题</label>
              <button aria-label={'上移第 '+(i+1)+' 段'} disabled={locked||!i} onClick={()=>{edit({rows:move(draft.rows,i,i-1)});setPage(Math.floor((i-1)/pageSize))}}>↑</button>
              <button aria-label={'下移第 '+(i+1)+' 段'} disabled={locked||i===draft.rows.length-1} onClick={()=>{edit({rows:move(draft.rows,i,i+1)});setPage(Math.floor((i+1)/pageSize))}}>↓</button>
              <button aria-label={'移除第 '+(i+1)+' 段'} disabled={locked} onClick={()=>edit({rows:draft.rows.filter(row=>row.key!==r.key)})}>移除</button>
            </div>
          </li>
        })}</ol>
        {!draft.rows.length&&<p>从左侧加入正文，按阅读顺序排列。</p>}
        <small>移除只影响本次呈现，源正文会保留。</small>
      </section>
      <section className="assembly-preview" aria-label="组稿预览">
        <header><strong>连续预览</strong><small>{draft.rows.length} 段</small>
          {maxPage>0&&<><button disabled={shown===0} onClick={()=>setPage(shown-1)}>上一组</button>
          <span>{shown+1} / {maxPage+1}</span><button disabled={shown>=maxPage} onClick={()=>setPage(shown+1)}>下一组</button></>}
        </header>
        <article key={shown}>
          <h1>{draft.title||'未命名组稿'}</h1>
          {draft.rows.slice(start,start+pageSize).map(r=>{
            const s=sources.get(r.variantId)!
            return <section key={r.key}>{r.includeTitle&&<h2>{s.nodeTitle}</h2>}<div>{s.variant.text}</div></section>
          })}
        </article>
      </section>
    </div>
    {leaving&&<Dialog title="保留未保存的编排" busy={busy} close={()=>setLeaving(undefined)}>
      <p>当前文档还有未保存的编排。离开会丢失本次改动。</p>
      <button data-initial onClick={()=>setLeaving(undefined)}>继续编辑</button>
      <button onClick={()=>{const next=leaving.run;setLeaving(undefined);next()}}>放弃本次编排</button>
    </Dialog>}
    {archiving&&archiveTarget&&<Suspense fallback={<p role="status">正在打开历史归档工具…</p>}><HistoryPack returnLabel="返回组稿" projectId={projectId} target={archiveTarget} closeRequest={closeRequest} onClose={requested=>{setArchiving(false);if(requested)guard(()=>onClose(true))}}/></Suspense>}
    {exporting&&exportWork&&<ExportDialog projectId={projectId} work={exportWork} currentId={exportWork.chapters[0].id}
      closeNotice={error} assemblySourceHash={catalog.sourceHash} onClose={()=>{setExporting(false);setError('')}}/>}
  </div>
}
