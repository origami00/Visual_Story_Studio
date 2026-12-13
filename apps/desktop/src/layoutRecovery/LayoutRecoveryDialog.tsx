import {useRef,useState} from 'react'
import {Dialog} from '../UI'
import {LayoutStore} from '../layoutTemplates'
import {Diagram} from '../LayoutTemplateDialog'
import '../layoutExchange/exchange.css'
type Choice='keep'|'previous'|'safe'
const labels:Record<Choice,string>={keep:'保留磁盘上的当前配置',previous:'采用上次写入前的配置',safe:'建立标准布局（模板列表为空）'}
export function LayoutRecoveryDialog({bounds,onClose,readOnlySession}:{bounds:{width:number;height:number};onClose:()=>void;readOnlySession:boolean}){
 const [store]=useState(()=>new LayoutStore()),[choice,setChoice]=useState<Choice|''>(''),[ack,setAck]=useState(false),[busy,setBusy]=useState(false),[error,setError]=useState(''),[result,setResult]=useState('')
 const active=useRef(false),composing=useRef(false),info=store.recovery,preview=choice?store.recoveryPreview(choice):undefined
 async function run(action:'preserve'|Choice){if(active.current||composing.current)return;active.current=true;setBusy(true);setError('');try{const receipt=await store.recover(action,ack);setResult('保全副本已核对：'+receipt.backup+(receipt.changed?'。配置恢复已完成；请先保存正文，再正常关闭并重开应用。当前编辑和辅助窗口保持。':'。原配置、意图和当前编辑保持。'));setAck(false)}catch(e){setError(e instanceof DOMException?'本机配置操作未能确认。请检查可用空间或存储权限，保全与恢复意图不会自动丢弃。':e instanceof Error?e.message:'无法确认本机配置操作，请重新打开恢复面板核验。')}finally{active.current=false;setBusy(false)}}
 function dismiss(){if(!active.current&&!composing.current)onClose()}
 return <Dialog title="布局恢复与诊断" busy={busy} close={dismiss} error={error}><div className="layout-exchange" onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}} onKeyDown={e=>{e.stopPropagation();if((e.nativeEvent.isComposing||e.keyCode===229)&&e.key==='Escape')e.preventDefault()}}>
  <p>{info?.reason??store.warning??'本机配置可读取，目前没有未确认的布局恢复意图。'}</p>
  <p>本面板只处理本机界面配置，不读取或回滚正文，不自动打开、关闭或重试辅助窗口。</p>
  {info&&<>
   <p>任何修复前都会在本机保留原始存储值并读回核对。若空间不足或配置已变化，会停止修复。未来或无法辨识的格式只允许保全。</p>
   {info.choices.length>0&&<label>恢复方案<select aria-label="布局恢复方案" disabled={busy||!!result} value={choice} onChange={e=>{setChoice(e.target.value as Choice|'');setAck(false)}}><option value="">请选择…</option>{info.choices.map(c=><option key={c} value={c}>{labels[c]}</option>)}</select></label>}
   {preview&&<section aria-label="恢复配置预览"><h3>{labels[choice as Choice]}</h3><Diagram layout={preview.active} bounds={bounds} hidden={[]}/><p>本机模板 {preview.templates.length} 个；本次只保存配置，当前布局不立即切换。</p></section>}
   {!result&&<><label><input type="checkbox" disabled={busy} checked={ack} onChange={e=>setAck(e.target.checked)}/>我已核对范围，先保全原值；不改正文</label><div className="actions"><button disabled={busy||!ack} onClick={()=>void run('preserve')}>仅保全原配置</button><button disabled={busy||!ack||!choice} onClick={()=>choice&&void run(choice)}>确认保全并恢复配置</button></div></>}
  </>}
  {readOnlySession&&<p>本次启动已使用临时安全布局。修复后不强制刷新，正常重开时再读取已确认的配置。</p>}{result&&<p role="status">{result}</p>}
  <div className="actions"><button data-initial disabled={busy} onClick={dismiss}>返回本机布局</button></div>
 </div></Dialog>
}
