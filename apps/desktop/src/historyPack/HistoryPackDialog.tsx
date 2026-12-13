import {useEffect,useRef,useState} from 'react'
import {Dialog} from '../UI'
import {explain} from '../native'
import {checkedPreview,checkedText,packApi,sameTarget,type Comparison,type Listed,type Preview,type Target,type TextPage,type Unit} from './api'
import './pack.css'
type Props={projectId:string;target:Target;closeRequest:number;onClose:(requested:boolean)=>void;returnLabel?:string}
export function HistoryPackDialog(props:Props){return <HistoryPackPanel key={props.projectId+':'+JSON.stringify(props.target)} {...props}/>}
function HistoryPackPanel({projectId,target,closeRequest,onClose,returnLabel='返回高级版本'}:Props){
 const [items,setItems]=useState<Listed[]>([]),[before,setBefore]=useState<number|null>(null),[selected,setSelected]=useState<string[]>([])
 const [preview,setPreview]=useState<Preview>(),[opened,setOpened]=useState<Preview>(),[ack,setAck]=useState(false)
 const [version,setVersion]=useState(''),[unit,setUnit]=useState<Unit>(),[page,setPage]=useState<TextPage>(),[starts,setStarts]=useState([0])
 const [comparison,setComparison]=useState<Comparison>(),[busy,setBusy]=useState(false),[error,setError]=useState(''),[message,setMessage]=useState('')
 const job=useRef<string|null>(null),active=useRef(false),live=useRef(true),lastClose=useRef(closeRequest),queued=useRef<boolean|null>(null)
 const tokens=useRef(new Set<string>())
 function cancel(){if(job.current)void packApi.cancel(job.current).catch(()=>{})}
 async function release(token:string){tokens.current.delete(token);await packApi.release(token)}
 async function accept(p:Preview,auth:boolean){try{checkedPreview(p,auth)}catch(e){await packApi.release(p.token).catch(()=>{});throw e}tokens.current.add(p.token);if(!live.current){await release(p.token);throw Error('HISTORY_PACK_CANCELLED')}return p}
 async function run(action:(id:string)=>Promise<void>){if(active.current)return;active.current=true;setBusy(true);setError('');setMessage('');const id=crypto.randomUUID();job.current=id;try{await action(id)}catch(e){if(live.current)setError(explain(e))}finally{job.current=null;active.current=false;if(live.current){setBusy(false);if(queued.current!==null){const requested=queued.current;queued.current=null;onClose(requested)}}}}
 function close(requested=false){if(active.current){queued.current=queued.current===true||requested;cancel()}else onClose(requested)}
 useEffect(()=>{live.current=true;void run(async()=>{const list=await packApi.list(projectId,target,null);if(live.current){setItems(list.items);setBefore(list.nextBefore)}});return()=>{live.current=false;cancel();for(const token of tokens.current)void packApi.release(token).catch(()=>{})}},[projectId,target])
 useEffect(()=>{if(lastClose.current!==closeRequest){lastClose.current=closeRequest;close(true)}},[closeRequest])
 async function invalidate(){setAck(false);const old=preview;setPreview(undefined);if(old)await release(old.token)}
 async function choose(ids:string[]){await invalidate();setSelected(ids)}
 async function generate(id:string){await invalidate();const p=await accept(await packApi.preview({projectId,target,versionIds:selected},id),true);if(p.summary.projectId!==projectId||!sameTarget(p.summary.target,target)||p.summary.versions.filter(v=>v.selected).map(v=>v.id).sort().join()!==[...selected].sort().join()){await release(p.token);throw Error('HISTORY_PACK_INVALID')}setPreview(p)}
 async function open(id:string){const old=opened;setOpened(undefined);setVersion('');setUnit(undefined);setPage(undefined);setComparison(undefined);setStarts([0]);if(old)await release(old.token);const p=await packApi.open(id);if(p)setOpened(await accept(p,false))}
 async function read(id:string,v:string,u:Unit,start:number){setPage(undefined);const next=checkedText(await packApi.read(opened!.token,v,u.id,start,id),start,u);setVersion(v);setUnit(u);setPage(next)}
 const display=opened?.summary.versions.find(v=>v.id===version)
 return <Dialog title="历史归档副本" busy={busy} error={error} close={()=>close(false)}><div className="history-pack" onKeyDown={e=>{if(e.ctrlKey&&e.code==='KeyW'){e.preventDefault();e.stopPropagation();close(false)}}}>
  <p>生成独立、只读的历史包。所选版本、父链、原始快照及对应事务证据会一同保留，可能包含旧稿中已删除的内容。项目内历史不会减少。</p>
  <fieldset disabled={busy}><legend>选择检查点（最多 64 个）</legend><div className="history-pack-list">{items.map(item=><label key={item.id}><input type="checkbox" checked={selected.includes(item.id)} disabled={!selected.includes(item.id)&&selected.length>=64} onChange={e=>void run(()=>choose(e.target.checked?[...selected,item.id]:selected.filter(id=>id!==item.id)))}/>{item.label} · #{item.number} · <code>{item.id}</code></label>)}</div>
   {before!==null&&<button onClick={()=>void run(async()=>{const next=await packApi.list(projectId,target,before);setItems([...items,...next.items]);setBefore(next.nextBefore)})}>加载更早版本</button>}
   {!items.length&&<p>暂无可归档的检查点。可返回文稿创建命名版本。</p>}
   <button disabled={!selected.length} onClick={()=>void run(generate)}>核验并预览历史包</button>
  </fieldset>
  {preview&&<section><h3>生成预览</h3>{preview.summary.limitations?.map((text,i)=><p key={i}>{text}</p>)}<p>共 {preview.summary.versions.length} 个版本（含父链与同事务证据），{preview.summary.evidenceRows} 条证据。</p><p>归档文本引用 {preview.summary.sourceBytes.toLocaleString()} 字节 → 去重后 {preview.summary.uniqueBytes.toLocaleString()} 字节；完整清单 {preview.summary.jsonBytes.toLocaleString()} 字节 → 压缩包 {preview.summary.packageBytes.toLocaleString()} 字节。</p><details><summary>核对版本与父链</summary>{preview.summary.versions.map(v=><p className="history-pack-digest" key={v.id}>#{v.number} · {v.selected?'所选版本':'关联证据'} · {v.id}<br/>父版本：{v.parent??'无'}<br/>源快照：{v.snapshotHash}{v.units.length>0&&<><br/>正文单元：{v.units.map(u=>u.title).join('、')}</>}</p>)}</details><p className="history-pack-digest">SHA-256：{preview.summary.sha256}</p><label><input type="checkbox" checked={ack} disabled={busy} onChange={e=>setAck(e.target.checked)}/>我已核对归档范围，另存独立副本</label><button disabled={busy||!ack} onClick={()=>void run(async id=>{const out=await packApi.write(preview.token,preview.summary.sha256,ack,id);if(out){if(out.sha256!==preview.summary.sha256||out.bytes!==preview.summary.packageBytes)throw Error('HISTORY_PACK_INVALID');setMessage('归档副本已保存：'+out.path);setAck(false)}})}>选择位置并生成归档副本</button></section>}
  <section><h3>重开只读历史包</h3><button disabled={busy} onClick={()=>void run(open)}>原生选择并核验历史包</button>
   {opened&&<>{opened.summary.limitations?.map((text,i)=><p key={i}>{text}</p>)}<p>包内长度、摘要和关系校验已通过。此结果不证明来源真实；可与当前登记项目比对。</p><p className="history-pack-digest">来源项目：{opened.summary.projectId}<br/>作品：{opened.summary.target.workId}<br/>{opened.summary.target.kind==='variant'?<>节点：{opened.summary.target.nodeId} · 变体：{opened.summary.target.variantId}</>:<>文稿：{opened.summary.target.documentId} · {opened.summary.target.kind==='novel'?'小说':opened.summary.target.kind==='assembly'?'组合文稿':'剧本'}</>}<br/>SHA-256：{opened.summary.sha256}</p>{(opened.summary.projectId!==projectId||!sameTarget(opened.summary.target,target))&&<p>此包来自其他项目或文稿，可只读查看；请打开对应登记文稿后再比对。</p>}<button disabled={busy||opened.summary.projectId!==projectId||!sameTarget(opened.summary.target,target)} onClick={()=>void run(async id=>{setComparison(undefined);const next=await packApi.compare(projectId,opened.token,id);if(next.versions.length!==opened.summary.versions.length||next.versions.some(v=>!opened.summary.versions.some(x=>x.id===v.id))||(next.allEqual&&!next.versions.every(v=>v.equal)))throw Error('HISTORY_PACK_INVALID');setComparison(next)})}>与当前登记项目版本比对</button>
    {comparison&&<p role="status">{comparison.diagnostic}</p>}
    <label>包内版本<select aria-label="包内版本" disabled={busy} value={version} onChange={e=>{setVersion(e.target.value);setUnit(undefined);setPage(undefined);setStarts([0])}}><option value="">选择版本…</option>{opened.summary.versions.map(v=><option key={v.id} value={v.id}>#{v.number} · {v.selected?'所选版本':'原始关联证据'} · {v.id}</option>)}</select></label>
    {display&&<><p className="history-pack-digest">版本 {display.id}<br/>父版本：{display.parent??'无'}<br/>源快照摘要：{display.snapshotHash}</p>{display.arrangement?<section aria-label="归档编排"><h3>{display.arrangement.title} · 编排记录</h3><p>此记录仅封存编排与来源 ID，没有封存当时正文。</p><ol>{display.arrangement.placements.map(p=><li key={p.linkId} className="history-pack-digest">节点：{p.nodeId}<br/>变体：{p.variantId}<br/>原始使用：{p.sourceItemId}<br/>链接：{p.linkId} · 正文呈现：{p.bodyItemId}<br/>标题呈现：{p.titleItemId??'不显示标题'}</li>)}</ol></section>:!display.units.length&&<p>此关联版本仅保留原始快照与证据，未生成正文投影。</p>}{display.units.map(u=><button disabled={busy} key={u.id} aria-pressed={unit?.id===u.id} onClick={()=>void run(async id=>{setStarts([0]);await read(id,display.id,u,0)})}>{u.title}</button>)}</>}
    {page&&unit&&<><pre aria-label="归档正文">{page.text||'（空白）'}</pre><p>UTF-16 {page.start}–{page.end} / {page.utf16Units} · 全文字节 {page.bytes}</p><button disabled={busy||starts.length<2} onClick={()=>void run(async id=>{const next=starts.slice(0,-1);await read(id,version,unit,next.at(-1)!);setStarts(next)})}>上一页</button><button disabled={busy||page.nextStart===null} onClick={()=>void run(async id=>{const next=page.nextStart!;await read(id,version,unit,next);setStarts([...starts,next])})}>下一页</button></>}
   </>}
  </section>
  {message&&<p role="status">{message}</p>}
  <div className="actions">{busy&&<button onClick={cancel}>取消当前任务</button>}<button data-initial disabled={busy} onClick={()=>close(false)}>{returnLabel}</button></div>
 </div></Dialog>
}
