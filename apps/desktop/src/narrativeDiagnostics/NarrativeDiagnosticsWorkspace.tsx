import {useEffect,useId,useLayoutEffect,useMemo,useRef,useState} from 'react'
import {Icon} from '../Icons'
import {explain} from '../native'
import {diagnosticDomains,narrativeDiagnostics,type DiagnosticEvidence,type DiagnosticFinding,type DiagnosticLocation,type DiagnosticReport} from './types'
import './diagnostics.css'
export interface NarrativeDiagnosticsProps {projectId:string;documentId:string;workId:string;onClose:()=>void;onLocate?:(location:DiagnosticLocation,confirm?:()=>Promise<DiagnosticLocation|null>)=>void|Promise<void>;onDirtyChange?:(protectedRequest:boolean)=>void;initialFindingId?:string}
/** Host owns editor navigation; every location first passes a native recheck. */
export function NarrativeDiagnosticsWorkspace(p:NarrativeDiagnosticsProps){return <Workspace key={JSON.stringify([p.projectId,p.documentId,p.workId])} {...p}/>}
function Workspace(p:NarrativeDiagnosticsProps){
 const dialog=useRef<HTMLDialogElement>(null);const heading=useRef<HTMLHeadingElement>(null);const alive=useRef(false);const activeRequest=useRef(false);const headingId=useId();const callback=useRef(p.onDirtyChange);callback.current=p.onDirtyChange
 const [report,setReport]=useState<DiagnosticReport>();const [attempt,setAttempt]=useState(0);const [loading,setLoading]=useState(true);const [locating,setLocating]=useState(false);const [error,setError]=useState('');const [notice,setNotice]=useState('');const [domain,setDomain]=useState('');const [query,setQuery]=useState('');const [selection,select]=useState(p.initialFindingId??'')
 useLayoutEffect(()=>{alive.current=true;dialog.current!.showModal();heading.current?.focus();return()=>{alive.current=false;dialog.current?.close();callback.current?.(false)}},[])
 useLayoutEffect(()=>{callback.current?.(locating)},[locating])
 useEffect(()=>{let current=true;setLoading(true);setError('');void narrativeDiagnostics.read(p.projectId,p.documentId,p.workId).then(data=>{if(current)setReport(data)}).catch(cause=>{if(current)setError(explain(cause))}).finally(()=>{if(current)setLoading(false)});return()=>{current=false}},[p.projectId,p.documentId,p.workId,attempt])
 const visible=useMemo(()=>{const term=query.trim().normalize('NFKC').toLocaleLowerCase();return report?.findings.filter(f=>(!domain||f.domain===domain)&&(!term||[f.title,f.observation,f.question,...f.evidence.flatMap(e=>[e.label,...e.facts])].some(v=>v.normalize('NFKC').toLocaleLowerCase().includes(term))))??[]},[report,domain,query])
 const selected=visible.find(f=>f.id===selection)??visible[0]
 async function locate(finding:DiagnosticFinding,evidence:DiagnosticEvidence){
  if(!report||activeRequest.current||!p.onLocate)return;activeRequest.current=true;setLocating(true);setNotice('');setError('')
  try {const result=await narrativeDiagnostics.recheck({projectId:p.projectId,documentId:p.documentId,workId:p.workId,snapshot:report.snapshot,findingId:finding.id,targetKey:evidence.key});if(!alive.current)return;setReport(result.report)
   if(result.status==='changed'){setNotice('已保存事实发生变化，已重新检查。请核对最新证据后再定位。');return}
   if(result.status==='resolved'){setNotice('这项观察已变化或不再适用，已重新检查。');return}
   if(!result.location)throw new Error('找不到可定位的原始记录，请重新检查。')
   // Release the host guard before asking it to switch editors.
   callback.current?.(false);await p.onLocate(result.location,async()=>{
    const checked=await narrativeDiagnostics.recheck({projectId:p.projectId,documentId:p.documentId,workId:p.workId,snapshot:result.report.snapshot,findingId:finding.id,targetKey:evidence.key})
    if(!alive.current)return null;setReport(checked.report)
    if(checked.status!=='current'||!checked.location){setNotice('已保存事实发生变化，已重新检查。请核对最新证据后再定位。');return null}
    return checked.location
   })
  }catch(cause){if(alive.current)setError(explain(cause))}finally{activeRequest.current=false;if(alive.current)setLocating(false)}
 }
 return <dialog ref={dialog} aria-labelledby={headingId} className="nd-workspace" onCancel={e=>{e.preventDefault();if(!activeRequest.current)p.onClose()}}>
  <header className="nd-bar"><Icon name="graph"/><div><h2 ref={heading} tabIndex={-1} id={headingId}>结构与叙事诊断</h2><p>{report?.workTitle??'当前作品'} · 核对已保存事实</p></div><span className="nd-grow"/><button type="button" disabled={loading||locating} onClick={()=>{setNotice('');setAttempt(n=>n+1)}}>重新检查</button><button type="button" disabled={locating} onClick={p.onClose}>关闭</button></header>
  <p className="nd-intro">观察和提问供作者判断。这里不会修改正文、补写事实或给作品强制评分。</p>
  {error&&<p className="nd-notice" role="alert">{error}{report&&' 上次检查结果仍保留。'}</p>}
  <p className="nd-notice" role="status">{loading?'正在检查已保存的叙事事实…':notice}</p>
  {report&&<><div className="nd-sources" aria-label="本次检查范围">{report.sources.map(source=><div key={source.domain} data-state={source.status}><strong>{diagnosticDomains[source.domain as keyof typeof diagnosticDomains]??source.domain}</strong><span>{source.status==='ready'?'已检查':source.status==='unavailable'?'尚未提供':'未通过校验'}</span><small>{source.message}</small></div>)}</div>
   <details className="nd-counts"><summary>已保存事实与计数说明</summary><dl>{report.summary.map(c=><div key={c.label}><dt>{c.label} <b>{c.value}</b></dt><dd>{c.meaning}</dd></div>)}</dl></details>
   <div className="nd-filters"><label>检查范围<select aria-label="检查范围" value={domain} disabled={locating} onChange={e=>setDomain(e.target.value)}><option value="">全部观察</option>{Object.entries(diagnosticDomains).map(([id,label])=><option key={id} value={id}>{label}</option>)}</select></label><label>搜索证据<input type="search" aria-label="搜索诊断证据" placeholder="名称、作者说明或事实" value={query} disabled={locating} onChange={e=>setQuery(e.target.value)}/></label><span>{visible.length} 项观察</span></div>
   <div className="nd-body"><nav aria-label="叙事观察列表">{visible.map(f=><button type="button" key={f.id} disabled={locating} aria-pressed={selected?.id===f.id} onClick={()=>{select(f.id);setNotice('')}}><small>{diagnosticDomains[f.domain]}</small><strong>{f.title}</strong><span>{f.evidence[0]?.label}</span></button>)}</nav>
    <section className="nd-detail" aria-label="叙事观察证据">{selected?<><small>{diagnosticDomains[selected.domain]}</small><h3>{selected.title}</h3><p>{selected.observation}</p><blockquote>{selected.question}</blockquote><h4>已保存证据</h4>{selected.evidence.map(e=><article key={e.key}><header><strong>{e.label}</strong><button type="button" disabled={loading||locating||!p.onLocate} onClick={()=>void locate(selected,e)}>定位原始记录</button></header><ul>{e.facts.map((fact,i)=><li key={i}>{fact}</li>)}</ul></article>)}<small className="nd-recheck-note">定位前会重新核对项目、作品和来源；若事实已变，先展示最新结果。</small></>:<p>{report.findings.length?'没有符合筛选的观察。':'当前已检查范围内没有生成观察。请结合上方范围说明核对；这不代表故事已经完成。'}</p>}</section>
   </div>
  </>}
 </dialog>
}
