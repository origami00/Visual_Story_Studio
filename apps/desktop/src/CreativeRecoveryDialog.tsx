import { useRef, useState } from 'react'
import { Dialog } from './UI'
import { native, type Project } from './native'
import type { CreativeDraft, ResolveCreative } from './creativeRecovery'
export function CreativeRecoveryDialog({draft,projectId,busy,error,resolve,later}:{draft:CreativeDraft;projectId:string;busy:boolean;error:string;resolve:(request:ResolveCreative)=>Promise<boolean>;later:()=>void}){
 const [discard,setDiscard]=useState(false)
 const operation=useRef<{mode:'restore'|'discard';key:string}|undefined>(undefined)
 const [notice,setNotice]=useState('')
 function submit(mode:'restore'|'discard'){
  if(operation.current?.mode!==mode)operation.current={mode,key:crypto.randomUUID()}
  void resolve({projectId,checkpointId:draft.id,hash:draft.hash,entityType:draft.entityType,targetId:draft.targetId,baseRevision:draft.baseRevision,mode,commandId:operation.current.key})
 }
 const text=draft.body.kind==='variant'?draft.body.text:draft.body.lines.map(line=>line.text).join('\n\n')
 return <Dialog title={discard?'确认丢弃恢复草稿':'发现未提交的恢复草稿'} busy={busy} error={error} close={later}>
  <p>《{draft.title}》有一份{draft.body.kind==='screenplay'?'剧本':'正文变体'}恢复草稿。当前磁盘正文保持原样。</p>
  <pre className="creative-recovery-preview">{text||'（空白正文）'}</pre>
  {!draft.canRestore&&<p>基线已变化或完整恢复条件不满足。请先另存恢复数据，当前正文不会被覆盖。</p>}
  {!draft.canDiscard&&<p>目标当前不可写。此记录将保留，只能另存或稍后处理。</p>}
  {notice&&<p role="status">{notice}</p>}
  <div className="actions">
   <button disabled={busy} onClick={()=>void native.export(draft.title+' · 恢复数据',JSON.stringify(draft.body,null,2)).then(path=>{if(path)setNotice('已另存包含全部结构字段的 JSON 文本。')},()=>setNotice('未能另存，请保留项目中的恢复记录。'))}>另存恢复数据</button>
   {discard?<><button disabled={busy} onClick={()=>setDiscard(false)}>保留草稿</button><button disabled={busy||!draft.canDiscard} className="danger" onClick={()=>submit('discard')}>确认丢弃恢复草稿</button></>:<>
    <button data-initial disabled={busy} onClick={later}>稍后处理并返回项目库</button>
    <button disabled={busy||!draft.canDiscard} onClick={()=>setDiscard(true)}>丢弃草稿…</button>
    <button disabled={busy||!draft.canRestore} className="primary" onClick={()=>submit('restore')}>追加恢复</button>
   </>}
  </div>
 </Dialog>
}
