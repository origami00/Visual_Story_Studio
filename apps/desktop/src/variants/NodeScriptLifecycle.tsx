import {useEffect,useLayoutEffect,useRef,useState} from 'react'
import {Dialog} from '../UI'
import {explain} from '../native'
import {nodeScripts,type NodeScriptCatalog,type NodeScriptEntry,type NodeScriptRequest,type NodeScriptOutcome} from './nodeScreenplays'
import './nodeScripts.css'
interface Props {projectId:string;workId:string;title:string;closeRequest:number;onClose:(external:boolean)=>void|Promise<void>;onChanged?:()=>Promise<void>}
const definite=['REVISION_CONFLICT','COMMAND_INVALID','COMMAND_PERMISSION_DENIED','TARGET_NOT_FOUND','IDEMPOTENCY_KEY_REUSED','SCRIPT_LINK_INVALID','RECOVERY_PENDING','NODE_SCRIPT_CONTEXT_UNAVAILABLE']
const code=(e:unknown)=>e instanceof Error?e.message:String(e)
const message=(e:unknown)=>code(e)==='NODE_SCRIPT_CONTEXT_UNAVAILABLE'?'请先在故事骨架还原所属节点，并切回该节点的层级模板。':code(e)==='RECOVERY_PENDING'?'请先处理这份剧本的恢复草稿，再归档或还原。':explain(e)
export function NodeScriptLifecycle(p:Props){return <Workspace key={JSON.stringify([p.projectId,p.workId])} {...p}/>}
function Workspace(p:Props){
 const [catalog,setCatalog]=useState<NodeScriptCatalog>();const [loading,setLoading]=useState(true);const [busy,setBusy]=useState(false);const [archived,setArchived]=useState(false);const [query,setQuery]=useState('');const [error,setError]=useState('');const [notice,setNotice]=useState('');const [selection,setSelection]=useState<{entry:NodeScriptEntry;action:'archive'|'restore'}>();const [abandon,setAbandon]=useState(false)
 const alive=useRef(false),active=useRef(false),pending=useRef<NodeScriptRequest|undefined>(undefined);const lastClose=useRef(p.closeRequest);const external=useRef(false);const composing=useRef(false)
 function scope(value:NodeScriptCatalog){if(!value||value.projectId!==p.projectId||value.workId!==p.workId||!Array.isArray(value.entries)||value.entries.some(e=>![e.documentId,e.variantId,e.nodeId,e.title,e.nodeTitle].every(v=>typeof v==='string'&&v.length>0)||![e.archived,e.nodeArchived,e.currentTemplate,e.pendingDraft].every(v=>typeof v==='boolean')||![e.documentRevision,e.variantRevision,e.nodeRevision].every(n=>Number.isSafeInteger(n)&&n>0)))throw Error('INVALID_RECEIPT');return value}
 useLayoutEffect(()=>{alive.current=true;return()=>{alive.current=false}},[])
 async function load(notify=false){setLoading(true);setError('');try{const data=scope(await nodeScripts.list(p.projectId,p.workId));if(alive.current)setCatalog(data);if(notify)await p.onChanged?.()}catch(e){if(alive.current)setError(message(e))}finally{if(alive.current)setLoading(false)}}
 useEffect(()=>{void load()},[p.projectId,p.workId])
 async function close(fromWindow=false){if(fromWindow)external.current=true;if(composing.current){setNotice('请先完成当前输入。');return}if(active.current){setNotice('正在处理剧本状态，请等待确认。');return}if(pending.current){setAbandon(true);return}try{await p.onClose(external.current)}catch(e){setError(message(e))}}
 useEffect(()=>{if(lastClose.current!==p.closeRequest){lastClose.current=p.closeRequest;void close(true)}},[p.closeRequest])
 function accept(value:NodeScriptOutcome,r:NodeScriptRequest){if(typeof value?.replayed!=='boolean')throw Error('INVALID_RECEIPT');const data=scope(value.catalog);const receipt=value.receipt;const current=data.entries.find(e=>e.documentId===r.documentId&&e.variantId===r.variantId&&e.nodeId===r.nodeId);if(!receipt||receipt.documentId!==r.documentId||receipt.variantId!==r.variantId||receipt.nodeId!==r.nodeId||receipt.archived!==(r.action==='archive')||receipt.revision!==r.expectedDocumentRevision+1||!current||current.documentRevision<receipt.revision||current.variantRevision<r.expectedVariantRevision+1||current.nodeRevision<r.expectedNodeRevision+1||(!value.replayed&&(current.archived!==receipt.archived||current.documentRevision!==receipt.revision||current.variantRevision!==r.expectedVariantRevision+1||current.nodeRevision!==r.expectedNodeRevision+1)))throw Error('INVALID_RECEIPT');return {data,current}}
 async function submit(){
  if(active.current||composing.current||!selection)return;active.current=true;setBusy(true);setError('');setNotice('')
  const e=selection.entry;pending.current??={projectId:p.projectId,workId:p.workId,documentId:e.documentId,variantId:e.variantId,nodeId:e.nodeId,expectedDocumentRevision:e.documentRevision,expectedVariantRevision:e.variantRevision,expectedNodeRevision:e.nodeRevision,action:selection.action,commandId:crypto.randomUUID()}
  try{const r=pending.current;const outcome=await nodeScripts.mutate(r);const {data,current}=accept(outcome,r);if(!alive.current)return;pending.current=undefined;setCatalog(data);setArchived(current.archived);setSelection(undefined);setAbandon(false);setNotice(current.archived===(r.action==='archive')?(current.archived?'已归档。内容、节点关联、来源与历史均保留。':'已还原，可继续编辑原剧本。'):'原请求已提交，剧本已有后续状态；当前目录已重新读取。');try{await p.onChanged?.()}catch{setNotice('剧本状态已保存，但文档目录尚未更新。请重新读取后核对。')}}
  catch(e){if(definite.includes(code(e)))pending.current=undefined;if(alive.current)setError(message(e))}
  finally{active.current=false;if(alive.current){setBusy(false);if(external.current&&!pending.current)void close(true)}}
 }
 const entries=catalog?.entries.filter(e=>e.archived===archived&&(!query||[e.title,e.nodeTitle].some(v=>v.toLocaleLowerCase().includes(query.toLocaleLowerCase()))))??[]
 const blocked=(e:NodeScriptEntry)=>e.pendingDraft?'请先处理该剧本的恢复草稿。':e.archived&&e.nodeArchived?'请先在故事骨架还原「'+e.nodeTitle+'」。':e.archived&&!e.currentTemplate?'请先切回所属节点的层级模板。':''
 return <section className="ns-workspace" onKeyDown={e=>{if(e.ctrlKey&&e.code==='KeyW'){e.preventDefault();void close()}}} onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}><header><h2>节点剧本管理</h2><span>{p.title}</span><button disabled={busy||!!pending.current} onClick={()=>void load(true)}>重新读取</button><button disabled={busy} onClick={()=>void close()}>返回正文变体</button></header>
  <p>归档保留剧本内容、与节点的关联、来源和历史。还原前需要先还原所属故事节点。</p>
  <div className="ns-filters"><button disabled={busy} aria-pressed={!archived} onClick={()=>setArchived(false)}>活动剧本</button><button disabled={busy} aria-pressed={archived} onClick={()=>setArchived(true)}>已归档剧本</button><input type="search" aria-label="搜索节点剧本" placeholder="节点或剧本名称" value={query} onChange={e=>setQuery(e.target.value)}/></div>
  {loading&&<p role="status">正在读取已保存的节点剧本…</p>}{error&&!selection&&<p role="alert">{error}</p>}<p role="status">{notice}</p>
  {!loading&&catalog&&<ul className="ns-list">{entries.map(e=><li key={e.documentId} data-node-script-id={e.documentId} data-archived={e.archived}><div><strong>{e.title}</strong><p>所属节点：{e.nodeTitle}{e.nodeArchived?'（已归档）':''}</p><small>{e.archived?'已归档':'活动剧本'}</small></div><button disabled={busy||!!pending.current||!!blocked(e)} onClick={()=>{setError('');setSelection({entry:e,action:e.archived?'restore':'archive'})}}>{e.archived?'还原剧本':'归档剧本'}</button>{blocked(e)&&<p className="ns-reason">{blocked(e)}</p>}</li>)}{!entries.length&&<li>当前筛选下没有节点剧本。</li>}</ul>}
  {selection&&<Dialog title={selection.action==='archive'?'归档节点剧本':'还原节点剧本'} busy={busy} close={()=>{if(pending.current)setAbandon(true);else setSelection(undefined)}}>
   <p>{selection.action==='archive'?'归档「'+selection.entry.title+'」将保留内容、关联、来源和历史，暂时移出活动列表。':'还原「'+selection.entry.title+'」后，可继续编辑同一份剧本。'}</p>
   {error&&<p role="alert">{error}</p>}
   {pending.current&&<p>结果尚未确认，请使用同一请求重试。磁盘记录可能已经提交。</p>}
   <button disabled={busy} onClick={()=>void submit()}>{busy?'正在处理…':pending.current?'重试未确认操作':selection.action==='archive'?'确认归档剧本':'确认还原剧本'}</button><button disabled={busy||!!pending.current} onClick={()=>setSelection(undefined)}>取消</button>
   {abandon&&<div><p>返回会保留磁盘中的当前状态。重开时请先核对目录；不会重新执行此请求。</p><button disabled={busy} onClick={()=>{pending.current=undefined;setSelection(undefined);setAbandon(false);void close()}}>保留磁盘状态并返回</button><button disabled={busy} onClick={()=>setAbandon(false)}>继续核对</button></div>}
  </Dialog>}
 </section>
}
