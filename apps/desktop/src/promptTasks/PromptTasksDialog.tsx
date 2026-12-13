import {useEffect,useLayoutEffect,useRef,useState} from 'react'
import type {PromptApi,PromptDirectory,PromptSelection} from './types'
import {PromptDraft,checkedDirectory,scalars,validateFields} from './model'
import {promptError} from './native'
import './prompt-tasks.css'
interface Props {
 source:PromptSelection;label:string;draft?:PromptDraft;active:boolean;api:PromptApi;notice?:string
 onNew:()=>void;onClose:()=>void;onLocate:(id:string)=>Promise<void>
}
const sourceStates={unchanged:'源文未变',changed:'源文已改变',unavailable:'源文已不可用'}
function date(value:number){const d=new Date(value);return Number.isFinite(d.getTime())?d.toLocaleString('zh-CN'):'时间未知'}
export function PromptTasksDialog({source,label,draft,active,api,notice,onNew,onClose,onLocate}:Props){
 const dialog=useRef<HTMLDialogElement>(null),prompt=useRef<HTMLTextAreaElement>(null),composing=useRef(false),live=useRef(true),epoch=useRef(0)
 const [directory,setDirectory]=useState<PromptDirectory>();const [selected,setSelected]=useState<string|undefined>(draft?.saved?.id)
 const [loading,setLoading]=useState(true),[busy,setBusy]=useState(false),[error,setError]=useState(''),[message,setMessage]=useState(''),[discard,setDiscard]=useState(false)
 const [,render]=useState(0);const refresh=()=>render(n=>n+1)
 const [editing,setEditing]=useState(!!draft&&!draft.saved)
 const task=directory?.tasks.find(t=>t.id===selected)??(draft?.saved&&draft.saved.id===selected?draft.saved:undefined)
 const text=editing&&draft?draft.promptText:task?.promptText??''
 const pending=busy||draft?.phase==='saving'
 const dirty=!!draft?.dirty
 const current=useRef(active);current.current=active
 async function load(){
  if(!current.current)return
  const run=++epoch.current;setLoading(true);setError('')
  try{const value=checkedDirectory(await api.directory(source),source);if(live.current&&current.current&&run===epoch.current)setDirectory(value)}
  catch(error){if(live.current&&run===epoch.current)setError(promptError(error))}
  finally{if(live.current&&run===epoch.current)setLoading(false)}
 }
 useLayoutEffect(()=>{const d=dialog.current!;d.showModal();d.querySelector<HTMLElement>('input,textarea')?.focus();return()=>d.close()},[])
 useEffect(()=>{live.current=true;if(active)void load();else{++epoch.current;setLoading(false)}return()=>{live.current=false;++epoch.current}},[source.projectId,source.documentId,api,active])
 useEffect(()=>{if(draft&&!draft.saved){setEditing(true);setDiscard(false)}},[draft])
 function close(){if(composing.current||pending)return;if(dirty){setDiscard(true);return}onClose()}
 async function save(){
  if(!draft||!active||pending||discard||composing.current)return
  const invalid=validateFields(draft.taskType,draft.promptText);if(invalid){setError(invalid);return}
  ++epoch.current;setLoading(false);setBusy(true);setError('');setMessage('')
  const saving=draft.save(api);refresh()
  try{const task=await saving;if(!live.current)return;++epoch.current;setLoading(false);setDirectory(draft.directory);setSelected(task.id);setEditing(false);setMessage('已保存并冻结，后续正文修改不会改写这份提示词。')}
  catch(error){if(live.current)setError(promptError(error))}
  finally{if(live.current){setBusy(false);refresh()}}
 }
 async function copy(){
  if(!text||composing.current)return
  try{if(!navigator.clipboard?.writeText)throw new Error('clipboard unavailable');await navigator.clipboard.writeText(text);if(live.current)setMessage('已复制完整提示词。')}
  catch{prompt.current?.focus();prompt.current?.select();setMessage('已选中完整提示词，可按 Ctrl+C 复制。')}
 }
 async function locate(){
  if(!task||!active||pending||dirty||composing.current)return
  setBusy(true);setError('')
  try{const value=checkedDirectory(await api.directory(source),source);if(!live.current||!current.current)return;setDirectory(value);const checked=value.tasks.find(t=>t.id===task.id);if(!checked||checked.sourceState!=='unchanged')throw new Error('PROMPT_SOURCE_CHANGED');await onLocate(checked.id)}
  catch(error){if(live.current)setError(promptError(error))}
  finally{if(live.current)setBusy(false)}
 }
 function update(field:'taskType'|'promptText',value:string){if(draft?.update(field,value)){setError('');setMessage('');refresh()}}
 return <dialog ref={dialog} className="prompt-tasks" aria-label="提示任务" onCancel={event=>{event.preventDefault();close()}}
  onCompositionStartCapture={()=>{composing.current=true}} onCompositionEndCapture={()=>{composing.current=false}}
  onKeyDownCapture={event=>{if((event.ctrlKey||event.metaKey)&&event.code==='KeyS'){event.preventDefault();if(editing&&!event.nativeEvent.isComposing)void save()}if(event.key==='Escape'&&(event.nativeEvent.isComposing||composing.current)){event.preventDefault();event.stopPropagation()}}}>
  <header><div><h2>提示任务</h2><p>{label}</p></div><button type="button" onClick={close} disabled={pending}>关闭提示任务</button></header>
  {!active&&<p role="alert">当前文稿已切换，原文稿的草稿仍保留。请返回原文稿后保存或定位，也可先复制保留。</p>}
  <div className="pt-layout" inert={discard}><aside aria-label="提示任务记录">
   <button type="button" disabled={!active||pending||dirty||!source.selectedText} onClick={()=>{onNew();setEditing(true);setSelected(undefined);setError('');setMessage('')}}>从本次选区新建</button>
   {!source.selectedText&&<small>回到正文选择文字后，可生成新的提示任务。</small>}
   {dirty&&<button type="button" aria-pressed={editing} onClick={()=>{setEditing(true);setDiscard(false)}}>继续编辑草稿</button>}
   <div className="pt-list-head"><h3>已冻结任务</h3><button type="button" onClick={()=>void load()} disabled={!active||pending||loading}>刷新记录</button></div>
   {loading?<p role="status">正在读取提示任务…</p>:directory?.tasks.length===0?<p>当前文稿还没有提示任务。</p>:null}
   <ul>{directory?.tasks.map(row=><li key={row.id}><button type="button" aria-current={!editing&&row.id===task?.id?true:undefined} disabled={pending} onClick={()=>{setSelected(row.id);setEditing(false);setError('');setMessage('')}}><strong>{row.taskType}</strong><span>{row.chapterTitle}</span><small>{date(row.createdAt)} · {sourceStates[row.sourceState]}</small></button></li>)}</ul>
  </aside><section className="pt-content" aria-label={editing?'编辑提示任务':'只读提示任务回顾'}>
   {editing&&draft?<>
    <h3>编辑本次提示任务</h3><p>保存后将冻结完整提示词与选区快照。请先核对，再保存。</p>
    <label>任务类型<input aria-label="任务类型" value={draft.taskType} readOnly={!draft.editable||!active} disabled={pending} onChange={event=>update('taskType',event.target.value)}/></label>
    <details><summary>本次选区快照 · {source.chapterTitle} · 修订 {source.expectedRevision}</summary><pre>{source.selectedText}</pre></details>
    <label>完整提示词<textarea aria-label="完整提示词" ref={prompt} value={draft.promptText} readOnly={!draft.editable||!active} disabled={pending} onChange={event=>update('promptText',event.target.value)} spellCheck={false}/></label>
    <small>{scalars(draft.promptText).toLocaleString('zh-CN')} / 40,000 字符</small>
    {draft.phase==='uncertain'&&<p role="status">上次保存结果尚未确认。本次内容已保留，核对重试时将使用相同请求。</p>}
    <div className="pt-actions"><button type="button" disabled={!active||pending} onClick={()=>void save()}>{draft.phase==='uncertain'?'核对并重试保存':'保存并冻结'}</button><button type="button" onClick={()=>void copy()} disabled={!text}>复制完整提示词</button></div>
   </>:task?<>
    <h3>{task.taskType}</h3><p>{date(task.createdAt)} · <strong>{sourceStates[task.sourceState]}</strong></p>
    <p>已保存的提示词只读；正文变化不会改写这份记录。</p>
    <details><summary>生成时的选区 · {task.chapterTitle} · 修订 {task.sourceRevision}</summary><pre>{task.selectedText}</pre></details>
    <label>已冻结的完整提示词<textarea aria-label="已冻结的完整提示词" ref={prompt} value={task.promptText} readOnly spellCheck={false}/></label>
    <div className="pt-actions"><button type="button" onClick={()=>void copy()}>复制完整提示词</button><button type="button" disabled={!active||pending||dirty||task.sourceState!=='unchanged'} onClick={()=>void locate()}>定位原选区</button></div>
    {task.sourceState!=='unchanged'&&<p>可查看生成时的选区。当前源文已变化或不可用，已停止自动定位。</p>}
    {dirty&&<p>草稿仍保留；请先保存或放弃草稿，再定位记录。</p>}
   </>:<p className="pt-empty">选择已冻结任务进行回顾，或从当前选区新建。</p>}
  </section></div>
  {error&&<p className="pt-error" role="alert">{error}</p>}{(message||notice)&&<p role="status">{message||notice}</p>}
  {discard&&<section className="pt-discard" role="alertdialog" aria-label="草稿尚未保存"><strong>草稿尚未保存</strong><p>{draft?.phase==='uncertain'?'保存结果尚未确认。建议先核对重试；放弃后仍可从任务记录查找已保存内容。':'放弃将关闭本次未保存草稿，可先复制完整提示词保留。'}</p><button type="button" autoFocus disabled={pending} onClick={()=>{setDiscard(false);requestAnimationFrame(()=>prompt.current?.focus())}}>继续编辑</button><button type="button" disabled={pending} onClick={()=>{if(!pending&&!composing.current)onClose()}}>放弃草稿并关闭</button></section>}
 </dialog>
}
