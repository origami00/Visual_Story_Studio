import {useEffect,useRef,useState} from 'react'
import {Dialog} from '../UI'
import {names,nameError,type Layouts,type Template} from '../layoutTemplates'
import type {Node} from '../layout'
import {checkedPreview,checkedTemplate,exchangeApi,explain,publicName,type Preview} from './api'
import './exchange.css'
function Tree({node}:{node:Node}){return 'kind'in node?<span>{names[node.kind]}</span>:<><span>{node.axis==='x'?'左右':'上下'}分栏 · {(node.ratio*100).toFixed(2)}% / {((1-node.ratio)*100).toFixed(2)}%</span><ol><li><Tree node={node.first}/></li><li><Tree node={node.second}/></li></ol></>}
export function LayoutExchangeDialog({source,layouts,readError,save,onClose,saved}:{source:Template;layouts:Layouts;readError:boolean;save:(next:Layouts)=>Promise<void>;onClose:()=>void;saved:(name:string)=>void}){
 const [alias,setAlias]=useState('共享布局'),[title,setTitle]=useState(''),[preview,setPreview]=useState<Preview>(),[mode,setMode]=useState<'export'|'import'>('export'),[ack,setAck]=useState(false),[busy,setBusy]=useState(false),[error,setError]=useState(''),[message,setMessage]=useState('')
 const active=useRef(false),live=useRef(true),composing=useRef(false),tokens=useRef(new Set<string>())
 useEffect(()=>{live.current=true;return()=>{live.current=false;for(const token of tokens.current)void exchangeApi.release(token).catch(()=>{})}},[])
 async function clear(){setAck(false);setPreview(undefined);for(const token of tokens.current){await exchangeApi.release(token);tokens.current.delete(token)}}
 async function accept(p:Preview){tokens.current.add(p.token);try{checkedPreview(p)}catch(error){await clear();throw error}if(!live.current){await exchangeApi.release(p.token);throw Error('LAYOUT_EXCHANGE_STALE')}setPreview(p);setTitle(p.template.name)}
 async function run(action:()=>Promise<void>){if(active.current||composing.current)return;active.current=true;setBusy(true);setError('');setMessage('');try{await action()}catch(e){if(live.current)setError(explain(e))}finally{active.current=false;if(live.current)setBusy(false)}}
 function dismiss(){if(!active.current&&!composing.current)onClose()}
 async function prepare(){await clear();if(!publicName(alias))throw Error('LAYOUT_EXCHANGE_NAME');setMode('export');await accept(await exchangeApi.preview({name:alias,layout:source.layout}))}
 async function inspect(){await clear();setMode('import');const p=await exchangeApi.inspect();if(p)await accept(p)}
 async function commit(){if(!preview||!ack)return;const request={token:preview.token,expectedSha256:preview.sha256,confirmed:ack};if(mode==='export'){const path=await exchangeApi.publish(request);if(path){setMessage('布局副本已另存：'+path);setAck(false)}}else{if(readError)throw Error('本机布局不可写，请先重新打开检查。');const issue=nameError(title,layouts.templates);if(issue)throw Error(issue);if(!publicName(title))throw Error('LAYOUT_EXCHANGE_NAME');const template=checkedTemplate(await exchangeApi.confirm(request,title));if(template.name!==title||JSON.stringify(template.layout)!==JSON.stringify(preview.template.layout))throw Error('LAYOUT_EXCHANGE_INVALID');await save({...layouts,templates:[...layouts.templates,template]});saved(template.name);await clear();setMessage('已新增本机模板；当前布局和辅助窗口保留。')}}
 return <Dialog title="布局安全交换" busy={busy} error={error} close={dismiss}><div className="layout-exchange" onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}} onKeyDown={e=>{e.stopPropagation();if(e.nativeEvent.isComposing||e.keyCode===229){if(e.key==='Escape'||e.key==='Enter')e.preventDefault()}}}>
  <p>只交换主窗口分区、角色和比例。项目定位、辅助窗口、正文和设备信息不会写入共享文件。</p>
  <label>分享名称<input aria-label="分享名称" maxLength={40} value={alias} disabled={busy||!!preview} onChange={e=>setAlias(e.target.value)}/></label>
  <div className="actions"><button disabled={busy} onClick={()=>void run(prepare)}>预览选中布局的共享副本</button><button disabled={busy||readError} onClick={()=>void run(inspect)}>原生选择并核验布局文件</button></div>
  {preview&&<section aria-label="布局交换预览"><h3>{mode==='export'?'共享副本预览':'导入副本预览'}</h3><p>{preview.template.name} · {preview.bytes} 字节</p><code>{preview.sha256}</code><ol className="layout-exchange-tree"><li><Tree node={preview.template.layout}/></li></ol>
   {mode==='import'&&<label>新本机模板名称<input aria-label="新本机模板名称" maxLength={40} disabled={busy} value={title} onChange={e=>{setTitle(e.target.value);setAck(false)}}/></label>}
   <label><input type="checkbox" disabled={busy} checked={ack} onChange={e=>setAck(e.target.checked)}/>{mode==='export'?'我已核对公开名称和布局，另存共享文件':'我已核对布局，新增本机模板并保留现有配置'}</label>
   <div className="actions"><button disabled={busy} onClick={()=>void run(clear)}>清除预览</button><button disabled={busy||!ack||(mode==='import'&&readError)} onClick={()=>void run(commit)}>{mode==='export'?'选择文件夹并另存 JSON':'确认新增本机模板'}</button></div>
  </section>}
  {readError&&<p role="status">本机布局暂不可写；仍可另存经核验的布局副本。</p>}{message&&<p role="status">{message}</p>}
  <div className="actions"><button data-initial disabled={busy} onClick={dismiss}>返回布局模板</button></div>
 </div></Dialog>
}
