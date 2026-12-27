import { useEffect, useId, useMemo, useRef, useState } from 'react'
import type { FormEvent } from 'react'
import type { Work } from '../native'
import type { SearchKind, SearchMode, SearchNavigator } from './navigation'
import { MediaIdentity,mediaTitle } from './MediaIdentity'
import { WorkRelationRecord } from './WorkRelationRecord'
import { searchApi } from './native'
import type { SearchApi, SearchCatalog, SearchPage, SearchResolution, SearchScope } from './native'
import './search.css'
export interface ProjectSearchProps extends SearchScope {onClose:()=>void;onNavigate:SearchNavigator;api?:SearchApi;mode?:SearchMode;manuscripts?:readonly Work[]}
const labels:Record<SearchKind,string>={mapMarker:'地图标记',assetVersion:'固定素材版本',boardCard:'故事板卡片',work:'作品',document:'文档',text:'正文',chapter:'章节',storyNode:'故事骨架',storyEvent:'事件',character:'人物',loreEntity:'设定',world:'世界',timeline:'时间线',settingRule:'设定规则',contentVariant:'正文变体',comment:'书签与批注'}
const errors:Record<string,string>={SEARCH_STALE:'内容已变化，请重新搜索后打开。',SEARCH_TARGET_UNAVAILABLE:'原命中已失效。目标已删除、归档、更新或超出当前范围，请重新搜索。',SEARCH_CANCELLED:'搜索已取消。',SEARCH_INVALID:'无法读取此搜索请求或项目记录，请刷新后重试。',SEARCH_RECORD_LIMIT:'目标超出读取上限，请缩小范围后重试。',SEARCH_REFERENCE_LIMIT:'引用语境超出读取上限，当前无法完整核对。'}
function fieldLabel(field:string){
 const known:Record<string,string>={
   timeModel:'时间模型标识',timeModelLabel:'时间模型',category:'类别',
   'scene/number':'场号','scene/setting':'内外景','scene/location':'剧本地点',
   'speech/characterNameSnapshot':'台本名','speech/delivery':'说话方式',
   'speech/parenthetical':'表演提示','speech/dialogueType':'对白类型',
   text:'正文',title:'名称',description:'说明',summary:'摘要',workDisplayName:'作品内人物名',workRole:'作品角色说明',quote:'摘录',body:'批注',functions:'叙事功能','scene/goal':'场景目标','scene/conflict':'场景冲突','scene/outcome':'场景结果','scene/time':'场景时间','scene/place':'场景地点'}
 const tag = /^functions\/(\d+)$/.exec(field)
 if (tag) return `叙事功能 · 第 ${Number(tag[1]) + 1} 项`
 if(known[field])return known[field];if(field.startsWith('aliases/'))return '人物别名';if(field.startsWith('profile/'))return '人物档案';if(field.startsWith('scene/clues/'))return '场景线索';if(field.startsWith('attributes/'))return '自定义属性';return field
}
function message(error:unknown){const raw=typeof error==='string'?error:error instanceof Error?error.message:'搜索暂时不可用。';return errors[raw]??raw}
export function ProjectSearch({projectId,documentId,workId,onClose,onNavigate,api=searchApi,mode='literal',manuscripts}:ProjectSearchProps){
 const semantic=mode==='semantic'
 const [text,setText]=useState('');const [work,setWork]=useState('');const [world,setWorld]=useState('');const [kind,setKind]=useState<SearchKind|''>('')
 const [catalog,setCatalog]=useState<SearchCatalog|null>(null);const [page,setPage]=useState<SearchPage|null>(null);const [detail,setDetail]=useState<SearchResolution|null>(null)
 // Number only chapters in a matching revision. The native item ID, never
 // the display number or the title, determines where a result opens.
 const chapterNumbers = useMemo(() => {
   const numbers = new Map<string, number>()
   if (!page || !manuscripts) return numbers
   const wanted = new Map(page.hits.filter(h => ['chapter', 'text', 'comment'].includes(h.target.kind))
     .map(h => [h.target.context.documentId, h.target.context.documentRevision]))
   for (const doc of manuscripts) {
     if (!doc.sectioned || wanted.get(doc.documentId) !== doc.revision) continue
     let index = 0
     for (const item of doc.chapters) if (!item.archived) numbers.set(item.id, ++index)
   }
   return numbers
 }, [manuscripts, page])
 const [busy,setBusy]=useState(false);const [opening,setOpening]=useState(false);const [error,setError]=useState('');const [status,setStatus]=useState('输入要查找的文字。')
 const epoch=useRef(0);const request=useRef<string|null>(null);const snapshot=useRef<string|null>(null);const mounted=useRef(true);const input=useRef<HTMLInputElement>(null);const heading=useId()
 const drop=()=>{const requestId=request.current;const snapshotId=snapshot.current;request.current=null;snapshot.current=null;if(requestId)void api.cancel(projectId,requestId).catch(()=>{});if(snapshotId)void api.release(projectId,snapshotId).catch(()=>{})}
 useEffect(()=>{mounted.current=true;const run=++epoch.current;setPage(null);setDetail(null);setCatalog(null);setWork('');setWorld('');setKind('');setError('');setBusy(false);setOpening(false);input.current?.focus();void api.catalog({projectId,documentId,workId}).then(data=>{if(mounted.current&&run===epoch.current)setCatalog(data)}).catch(e=>{if(mounted.current&&run===epoch.current)setError(message(e))});return()=>{mounted.current=false;++epoch.current;drop()}},[projectId,documentId,workId,api,mode])
 const cancel=()=>{++epoch.current;drop();setBusy(false);setOpening(false);setPage(null);setDetail(null);setError('');setStatus('搜索已取消，结果已释放。')}
 const start=async(event:FormEvent)=>{event.preventDefault();const normalized=text.replace(/\r\n?/g,'\n');if(!normalized.trim()||normalized.length>256){setError('请输入 1–256 个 UTF-16 单位的非空文字。');return}drop();const run=++epoch.current;const requestId=crypto.randomUUID();request.current=requestId;setBusy(true);setOpening(false);setPage(null);setDetail(null);setError('');setStatus('正在项目中查找…');try{const data=await api.search({mode,projectId,documentId,workId,requestId,text:normalized,filterWorkId:work||null,worldId:world||null,kinds:kind?[kind]:[]});if(!mounted.current||run!==epoch.current){void api.release(projectId,data.snapshotId).catch(()=>{});return}snapshot.current=data.snapshotId;setPage(data);setCatalog(data.catalog);setStatus(data.hits.length?'选择结果查看上下文与引用。':data.limited||data.skipped?'已检查的范围内没有命中；部分内容未能检查。':'没有找到匹配文字。')}catch(e){if(mounted.current&&run===epoch.current){setError(message(e));setStatus('搜索未完成。')}}finally{if(mounted.current&&run===epoch.current)setBusy(false)}}
 const act=async<T,>(operation:()=>Promise<T>,done:(value:T)=>void|Promise<void>)=>{const run=epoch.current;if(opening||busy)return;setOpening(true);setError('');try{const value=await operation();if(mounted.current&&run===epoch.current)await done(value)}catch(e){if(mounted.current&&run===epoch.current)setError(message(e))}finally{if(mounted.current&&run===epoch.current)setOpening(false)}}
 const go=(load:()=>Promise<import('./navigation').SearchNavigationTarget>)=>void act(load,target=>onNavigate(target,load))
 const move=(offset:number)=>{if(!page)return;void act(()=>api.page(projectId,page.snapshotId,offset),data=>{setPage(data);setDetail(null)})}
 const close=()=>{++epoch.current;drop();onClose()}
 return <section className="project-search" aria-labelledby={heading}>
  <header><div><h2 id={heading}>{semantic?'跨作品与世界关系检索':'项目搜索与引用'}</h2><p>{semantic?'从名字、别名或文字命中出发，沿已有关系追踪最多两步，并显示依据。':'精确匹配；每个字段显示首个命中。'}世界筛选依据已有设定引用与时间线关联。</p></div><button type="button" onClick={close}>关闭搜索</button></header>
  <form onSubmit={start}><label>查找文字<input ref={input} value={text} maxLength={256} onChange={e=>setText(e.target.value)} /></label>
   <label>作品<select aria-label="作品" value={work} onChange={e=>setWork(e.target.value)}><option value="">全部作品</option>{catalog?.works.map(w=><option key={w.id} value={w.id}>{w.title}</option>)}</select></label>
   <label>类型<select aria-label="类型" value={kind} onChange={e=>setKind(e.target.value as SearchKind|'')}><option value="">全部类型</option>{catalog?.kinds.map(k=><option key={k} value={k}>{labels[k]}</option>)}</select></label>
   <label>关联世界<select aria-label="关联世界" value={world} onChange={e=>setWorld(e.target.value)}><option value="">全部世界</option>{catalog?.worlds.map(w=><option key={w.id} value={w.id}>{w.title}</option>)}</select></label>
   <button type="submit" disabled={!catalog||busy}>搜索</button>{(busy||page)&&<button type="button" onClick={cancel}>取消并释放</button>}
  </form>
  <p role="status">{status}</p>{error&&<p role="alert">{error}</p>}
  {page&&<><p>已捕获 {page.capturedCount} 条结果{page.limited?'，已达扫描或结果上限':''}{page.skipped?`，${page.skipped} 条记录超限或类型暂不支持`:''}。{(page.limited||page.skipped>0)&&'结果不完整，可缩小范围再查找。'}</p>
   <div className="search-columns"><div>
    <ol start={page.offset+1} aria-label="搜索结果">{page.hits.map(hit=>{
     const {workId,worldId,screenplayParagraph,chapterId}=hit.target.context
     const chapterNumber=chapterId && chapterNumbers.get(chapterId)
     return <li key={hit.id}>
      <button type="button" disabled={opening} aria-pressed={detail?.hit.id === hit.id} onClick={()=>{
        setDetail(null)
        void act(()=>api.resolve(projectId,page.snapshotId,hit.id),value=>setDetail(value))
      }}>
       <span>{labels[hit.target.kind]} · {mediaTitle(hit.target,hit.title)}</span>
       <span className="search-hit-context">
        {workId&&<small>作品：{catalog?.works.find(w=>w.id===workId)?.title??'当前作品'}</small>}
        {worldId&&<small>世界：{catalog?.worlds.find(w=>w.id===worldId)?.title??'关联世界'}</small>}
        {chapterNumber&&<small>第 {chapterNumber} 章</small>}
        {screenplayParagraph!=null&&<small>剧本第 {screenplayParagraph} 段</small>}
        {!hit.evidence&&<small>{fieldLabel(hit.field)}</small>}
       </span>
       <span className="search-snippet">{hit.evidence?`关联：${hit.evidence.seed.title} → ${hit.evidence.steps.map(step=>step.relation).join(' → ')}`:<>{hit.before}<mark>{hit.matched}</mark>{hit.after}</>}</span>
      </button>
     </li>
    })}</ol>
   <nav aria-label="结果分页"><button type="button" disabled={opening||page.offset===0} onClick={()=>move(Math.max(0,page.offset-50))}>上一页</button><span>第 {Math.floor(page.offset/50)+1} 页</span><button type="button" disabled={opening||page.nextOffset===null} onClick={()=>page.nextOffset!==null&&move(page.nextOffset)}>下一页</button></nav></div>
   {detail&&<aside aria-label="命中上下文与引用"><h3>{mediaTitle(detail.hit.target,detail.hit.title)}</h3><MediaIdentity target={detail.hit.target}/><p className="search-snippet">{detail.hit.before}<mark>{detail.hit.matched}</mark>{detail.hit.after}</p><p>依据：{fieldLabel(detail.hit.field)}</p>{detail.hit.evidence&&<div className="search-evidence" aria-label="匹配路径"><h4>匹配依据与路径</h4><p>原始命中：{detail.hit.evidence.seed.title} · {fieldLabel(detail.hit.evidence.seed.field)}</p><p className="search-snippet">{detail.hit.evidence.seed.before}<mark>{detail.hit.evidence.seed.matched}</mark>{detail.hit.evidence.seed.after}</p><button type="button" disabled={opening} onClick={()=>go(async()=>{const value=await api.resolve(projectId,page.snapshotId,detail.hit.id);if(!value.hit.evidence)throw new Error('原始命中已不可用。');return value.hit.evidence.seed.target})}>打开原始命中</button><ol>{detail.hit.evidence.steps.map((step,i)=><li key={step.id}><p>{step.relation} → {mediaTitle(step.target,step.title)}</p><MediaIdentity target={step.target}/>{step.context&&<p>{step.context}</p>}{step.workRelation&&<WorkRelationRecord evidence={step.workRelation} works={catalog?.works}/>}<button type="button" disabled={opening} onClick={()=>go(async()=>{const value=await api.resolve(projectId,page.snapshotId,detail.hit.id);const target=value.hit.evidence?.steps[i]?.target;if(!target)throw new Error('关系目标已不可用。');return target})}>打开第 {i+1} 步目标</button></li>)}</ol></div>}<button type="button" disabled={opening} onClick={()=>go(async()=>(await api.resolve(projectId,page.snapshotId,detail.hit.id)).hit.target)}>{detail.hit.evidence?'打开关系目标':'打开准确命中'}</button><h4>稳定引用与关系</h4>{detail.references.length===0&&<p>未记录可用引用。</p>}{detail.referencesLimited&&<p>部分引用未能读取，或已达 100 项上限。</p>}<ul>{detail.references.map(ref=><li key={ref.id}><button type="button" disabled={opening} onClick={()=>go(()=>api.follow(projectId,page.snapshotId,detail.hit.id,ref.id))}>{ref.relation} · {mediaTitle(ref.target,ref.title)}</button><MediaIdentity target={ref.target}/>{ref.context&&<p>{ref.context}</p>}{ref.workRelation&&<WorkRelationRecord evidence={ref.workRelation} works={catalog?.works}/>}</li>)}</ul></aside>}
   </div><button type="button" disabled={opening} onClick={()=>go(()=>api.origin(projectId,page.snapshotId))}>返回搜索前的文档</button></>}
 </section>
}
