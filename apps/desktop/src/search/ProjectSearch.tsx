import { useEffect, useId, useRef, useState } from 'react'
import type { FormEvent } from 'react'
import type { SearchKind, SearchNavigator } from './navigation'
import { searchApi } from './native'
import type { SearchApi, SearchCatalog, SearchPage, SearchResolution, SearchScope } from './native'
import './search.css'
export interface ProjectSearchProps extends SearchScope {onClose:()=>void;onNavigate:SearchNavigator;api?:SearchApi}
const labels:Record<SearchKind,string>={work:'作品',document:'文档',text:'正文',chapter:'章节',storyNode:'故事骨架',storyEvent:'事件',character:'人物',loreEntity:'设定',world:'世界',timeline:'时间线',settingRule:'设定规则',contentVariant:'正文变体',comment:'书签与批注'}
const errors:Record<string,string>={SEARCH_STALE:'内容已变化，请重新搜索后打开。',SEARCH_TARGET_UNAVAILABLE:'目标已删除、归档或不再属于当前范围。',SEARCH_CANCELLED:'搜索已取消。',SEARCH_INVALID:'无法读取此搜索请求或项目记录，请刷新后重试。',SEARCH_RECORD_LIMIT:'目标超出读取上限，请缩小范围后重试。',SEARCH_REFERENCE_LIMIT:'引用语境超出读取上限，当前无法完整核对。'}
function message(error:unknown){const raw=typeof error==='string'?error:error instanceof Error?error.message:'搜索暂时不可用。';return errors[raw]??raw}
export function ProjectSearch({projectId,documentId,workId,onClose,onNavigate,api=searchApi}:ProjectSearchProps){
 const [text,setText]=useState('');const [work,setWork]=useState('');const [world,setWorld]=useState('');const [kind,setKind]=useState<SearchKind|''>('')
 const [catalog,setCatalog]=useState<SearchCatalog|null>(null);const [page,setPage]=useState<SearchPage|null>(null);const [detail,setDetail]=useState<SearchResolution|null>(null)
 const [busy,setBusy]=useState(false);const [opening,setOpening]=useState(false);const [error,setError]=useState('');const [status,setStatus]=useState('输入要查找的文字。')
 const epoch=useRef(0);const request=useRef<string|null>(null);const snapshot=useRef<string|null>(null);const mounted=useRef(true);const input=useRef<HTMLInputElement>(null);const heading=useId()
 const drop=()=>{const requestId=request.current;const snapshotId=snapshot.current;request.current=null;snapshot.current=null;if(requestId)void api.cancel(projectId,requestId).catch(()=>{});if(snapshotId)void api.release(projectId,snapshotId).catch(()=>{})}
 useEffect(()=>{mounted.current=true;const run=++epoch.current;setPage(null);setDetail(null);setCatalog(null);setWork('');setWorld('');setKind('');setError('');setBusy(false);setOpening(false);input.current?.focus();void api.catalog({projectId,documentId,workId}).then(data=>{if(mounted.current&&run===epoch.current)setCatalog(data)}).catch(e=>{if(mounted.current&&run===epoch.current)setError(message(e))});return()=>{mounted.current=false;++epoch.current;drop()}},[projectId,documentId,workId,api])
 const cancel=()=>{++epoch.current;drop();setBusy(false);setOpening(false);setPage(null);setDetail(null);setError('');setStatus('搜索已取消，结果已释放。')}
 const start=async(event:FormEvent)=>{event.preventDefault();const normalized=text.replace(/\r\n?/g,'\n');if(!normalized.trim()||normalized.length>256){setError('请输入 1–256 个 UTF-16 单位的非空文字。');return}drop();const run=++epoch.current;const requestId=crypto.randomUUID();request.current=requestId;setBusy(true);setOpening(false);setPage(null);setDetail(null);setError('');setStatus('正在项目中查找…');try{const data=await api.search({projectId,documentId,workId,requestId,text:normalized,filterWorkId:work||null,worldId:world||null,kinds:kind?[kind]:[]});if(!mounted.current||run!==epoch.current){void api.release(projectId,data.snapshotId).catch(()=>{});return}snapshot.current=data.snapshotId;setPage(data);setCatalog(data.catalog);setStatus(data.hits.length?'选择结果查看上下文与引用。':data.limited||data.skipped?'已检查的范围内没有命中；部分内容未能检查。':'没有找到匹配文字。')}catch(e){if(mounted.current&&run===epoch.current){setError(message(e));setStatus('搜索未完成。')}}finally{if(mounted.current&&run===epoch.current)setBusy(false)}}
 const act=async<T,>(operation:()=>Promise<T>,done:(value:T)=>void|Promise<void>)=>{const run=epoch.current;if(opening||busy)return;setOpening(true);setError('');try{const value=await operation();if(mounted.current&&run===epoch.current)await done(value)}catch(e){if(mounted.current&&run===epoch.current)setError(message(e))}finally{if(mounted.current&&run===epoch.current)setOpening(false)}}
 const move=(offset:number)=>{if(!page)return;void act(()=>api.page(projectId,page.snapshotId,offset),data=>{setPage(data);setDetail(null)})}
 const close=()=>{++epoch.current;drop();onClose()}
 return <section className="project-search" aria-labelledby={heading}>
  <header><div><h2 id={heading}>项目搜索与引用</h2><p>精确匹配；每个字段显示首个命中。世界筛选依据已有设定引用与时间线关联。</p></div><button type="button" onClick={close}>关闭搜索</button></header>
  <form onSubmit={start}><label>查找文字<input ref={input} value={text} maxLength={256} onChange={e=>setText(e.target.value)} /></label>
   <label>作品<select aria-label="作品" value={work} onChange={e=>setWork(e.target.value)}><option value="">全部作品</option>{catalog?.works.map(w=><option key={w.id} value={w.id}>{w.title}</option>)}</select></label>
   <label>类型<select aria-label="类型" value={kind} onChange={e=>setKind(e.target.value as SearchKind|'')}><option value="">全部类型</option>{catalog?.kinds.map(k=><option key={k} value={k}>{labels[k]}</option>)}</select></label>
   <label>关联世界<select aria-label="关联世界" value={world} onChange={e=>setWorld(e.target.value)}><option value="">全部世界</option>{catalog?.worlds.map(w=><option key={w.id} value={w.id}>{w.title}</option>)}</select></label>
   <button type="submit" disabled={!catalog||busy}>搜索</button>{(busy||page)&&<button type="button" onClick={cancel}>取消并释放</button>}
  </form>
  <p role="status">{status}</p>{error&&<p role="alert">{error}</p>}
  {page&&<><p>已捕获 {page.capturedCount} 条结果{page.limited?'，已达扫描或结果上限':''}{page.skipped?`，${page.skipped} 条记录超限或类型暂不支持`:''}。{(page.limited||page.skipped>0)&&'结果不完整，可缩小范围再查找。'}</p>
   <div className="search-columns"><div><ol start={page.offset+1} aria-label="搜索结果">{page.hits.map(hit=><li key={hit.id}><button type="button" disabled={opening} onClick={()=>void act(()=>api.resolve(projectId,page.snapshotId,hit.id),value=>setDetail(value))}><span>{labels[hit.target.kind]} · {hit.title}</span><span className="search-snippet">{hit.before}<mark>{hit.matched}</mark>{hit.after}</span></button></li>)}</ol>
   <nav aria-label="结果分页"><button type="button" disabled={opening||page.offset===0} onClick={()=>move(Math.max(0,page.offset-50))}>上一页</button><span>第 {Math.floor(page.offset/50)+1} 页</span><button type="button" disabled={opening||page.nextOffset===null} onClick={()=>page.nextOffset!==null&&move(page.nextOffset)}>下一页</button></nav></div>
   {detail&&<aside aria-label="命中上下文与引用"><h3>{detail.hit.title}</h3><p className="search-snippet">{detail.hit.before}<mark>{detail.hit.matched}</mark>{detail.hit.after}</p><p>字段：{detail.hit.field}</p><button type="button" disabled={opening} onClick={()=>void act(()=>api.resolve(projectId,page.snapshotId,detail.hit.id),value=>onNavigate(value.hit.target))}>打开准确命中</button><h4>稳定引用与关系</h4>{detail.references.length===0&&<p>未记录可用引用。</p>}{detail.referencesLimited&&<p>部分引用未能读取，或已达 100 项上限。</p>}<ul>{detail.references.map(ref=><li key={ref.id}><button type="button" disabled={opening} onClick={()=>void act(()=>api.follow(projectId,page.snapshotId,detail.hit.id,ref.id),onNavigate)}>{ref.relation} · {ref.title}</button>{ref.context&&<p>{ref.context}</p>}</li>)}</ul></aside>}
   </div><button type="button" disabled={opening} onClick={()=>void act(()=>api.origin(projectId,page.snapshotId),onNavigate)}>返回搜索前的文档</button></>}
 </section>
}
