import {useLayoutEffect,useRef,useState} from 'react'
import {native} from '../native'
import {editorText} from '../lineEndings'
import type {Writer} from '../useWriter'
import type {ReviewLocation} from './api'
import {sameLocation} from './reviewLocation'
export function useReviewLocation(writer:Writer,close:()=>void){
 const [pending,setPending]=useState<ReviewLocation>();const closing=useRef(close);closing.current=close
 useLayoutEffect(()=>{
  if(!pending)return;if(writer.project?.id!==pending.projectId){setPending(undefined);return}let finished=false;let frame=0
  const locate=()=>{if(finished)return;const area=writer.field.current,current=writer.currentDocument();if(!area||!area.getClientRects().length||area.dataset.document!==pending.chapterId||document.querySelector('dialog[open]'))return
   finished=true;try{if(writer.composing.current||writer.saving.status!=='clean'||area.dataset.view!==String(writer.view)||!current||current.projectId!==pending.projectId||current.work.documentId!==pending.documentId||current.work.revision!==pending.documentRevision||current.chapterId!==pending.chapterId||area.value.slice(pending.start,pending.end)!==pending.text)throw Error('审阅位置已变化，请保存后重新运行扩展。');area.focus({preventScroll:true});area.setSelectionRange(pending.start,pending.end);area.dispatchEvent(new Event('select',{bubbles:true}))}catch(e){writer.fail(e instanceof Error?e.message:String(e))}finally{setPending(undefined)}
  }
  const observer=new MutationObserver(locate);observer.observe(document.body,{childList:true,subtree:true});frame=requestAnimationFrame(locate);const timer=setTimeout(()=>{if(!finished){finished=true;writer.fail('审阅正文未能显示准确位置，请重新运行扩展。');setPending(undefined)}},20000)
  return()=>{observer.disconnect();cancelAnimationFrame(frame);clearTimeout(timer)}
 },[pending,writer.view,writer.saving.status,writer.project?.id])
 return async(target:ReviewLocation,confirm?:()=>Promise<ReviewLocation|null>)=>{
  if(!confirm||writer.project?.id!==target.projectId)throw Error('请从当前已授权的审阅结果重新定位。')
  let failure:unknown;let checked:ReviewLocation|undefined
  const ok=await writer.navigateDocument(async()=>{try{
   const first=await confirm();if(!first||!sameLocation(first,target))throw Error('审阅证据已变化，请重新运行扩展。')
   const project=await native.refreshProject(target.projectId),work=project.works.find(w=>w.documentId===target.documentId),chapter=work?.chapters.find(c=>c.id===target.chapterId&&!c.archived)
   if(project.id!==target.projectId||!work||work.revision!==target.documentRevision||!chapter)throw Error('审阅文稿或保存版本已变化。')
   const text=editorText(chapter.text);const digest=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(text));const hash=Array.from(new Uint8Array(digest),n=>n.toString(16).padStart(2,'0')).join('')
   if(hash!==target.textSha256||text.slice(target.start,target.end)!==target.text)throw Error('无法核对审阅文字位置，请重新运行扩展。')
   const last=await confirm();if(!last||!sameLocation(last,target))throw Error('审阅证据已变化，请重新运行扩展。');checked=last
   return {project,documentId:target.documentId,chapterId:target.chapterId}
  }catch(e){failure=e;throw e}},()=>{closing.current();if(checked)setPending(checked)})
  if(!ok)throw failure??Error('当前输入尚未确认保存，请完成输入或保存后再定位。')
 }
}
