import {deferredDialog} from '../deferredDialog'
import {useLayoutEffect,useState} from 'react'
import type {Writer} from '../useWriter'
import {native} from '../native'
import {editorText} from '../lineEndings'
import {PromptDraft,checkedDirectory,openingSnapshot} from './model'
import {promptApi,promptError} from './native'
import {promptDestination,revealPrompt,type PromptDestination} from './navigation'
import {sameScope,type PromptApi,type PromptSelection} from './types'

const PromptTasksDialog = deferredDialog('提示任务', () => import('./PromptTasksDialog').then(m => m.PromptTasksDialog))

interface Panel {source:PromptSelection;label:string;draft?:PromptDraft}
export function usePromptTasks(writer:Writer,enterChapter:()=>void,api:PromptApi=promptApi){
 const [panel,setPanel]=useState<Panel>(),[jump,setJump]=useState<PromptDestination>()
 const currentScope=writer.project&&writer.work?{projectId:writer.project.id,workId:writer.work.id,documentId:writer.work.documentId}:undefined
 const active=!!panel&&sameScope(currentScope,panel.source)
 function close(){setPanel(undefined);writer.markHistoryDialog(false);enterChapter()}
 function create(){if(!panel||!active||panel.draft?.dirty)return;try{setPanel({...panel,draft:new PromptDraft(panel.source)})}catch(error){writer.fail(promptError(error))}}
 function open(mode:'create'|'review'){
  const {project,work,chapter,field}=writer;const input=field.current
  if(!project||!work||!chapter||!input||writer.busy||writer.blockedExit||panel||document.querySelector('dialog[open]'))return
  if(writer.composing.current){writer.fail('请先完成输入法组词，再打开提示任务。');return}
  if(!input.clientWidth||input.dataset.document!==chapter.id||input.dataset.view!==String(writer.view)){writer.fail('请先回到当前小说章节，再打开提示任务。');return}
  const value=input.value,start=input.selectionStart,end=input.selectionEnd
  try{const source=openingSnapshot({projectId:project.id,workId:work.id,documentId:work.documentId,chapterId:chapter.id,chapterTitle:chapter.title,expectedRevision:work.revision},value,start,end,mode);if(mode==='create'&&!source.selectedText)throw new Error('请先在当前章节选择文字，再生成提示任务。')}
  catch(error){writer.fail(promptError(error));return}
  void writer.openDocument(async()=>{
   const current=writer.currentDocument()
   if(!current||current.projectId!==project.id||current.work.id!==work.id||current.work.documentId!==work.documentId||current.chapterId!==chapter.id||writer.composing.current||input!==field.current||input.value!==value)throw new Error('正文或文稿已变化，请重新选择后打开提示任务。')
   const selected=current.work.chapters.find(ch=>ch.id===current.chapterId&&!ch.archived)
   if(!selected||editorText(selected.text)!==value)throw new Error('正文选区已变化，请重新打开提示任务。')
   const source=openingSnapshot({projectId:current.projectId,workId:current.work.id,documentId:current.work.documentId,chapterId:current.chapterId,chapterTitle:selected.title,expectedRevision:current.work.revision},value,start,end,mode)
   const document=project.manuscriptDocuments?.find(d=>d.documentId===source.documentId)?.title
   writer.markHistoryDialog(true)
   setPanel({source,label:work.title+(document?' · '+document:'')+' · '+selected.title,draft:mode==='create'?new PromptDraft(source):undefined})
  })
 }
 async function locate(id:string){
  if(!panel||!active||panel.draft?.dirty)throw new Error('请先处理当前草稿，再定位提示任务。')
  const origin=panel
  let failure:unknown
  const ok=await writer.openDocument(async()=>{
   try{
    const before=writer.currentDocument()
    if(!before||!sameScope({projectId:before.projectId,workId:before.work.id,documentId:before.work.documentId},origin.source))throw new Error('PROMPT_SCOPE_INVALID')
    const first=checkedDirectory(await api.directory(origin.source),origin.source)
    const task=first.tasks.find(t=>t.id===id);if(!task||task.sourceState!=='unchanged')throw new Error('PROMPT_SOURCE_CHANGED')
    const project=await native.refreshProject(origin.source.projectId)
    if(project.id!==origin.source.projectId)throw new Error('PROMPT_SCOPE_INVALID')
    const work=project.works.find(w=>w.id===task.workId&&w.documentId===task.documentId)
    const destination=promptDestination(work,origin.source,task)
    const final=checkedDirectory(await api.directory(origin.source),origin.source).tasks.find(t=>t.id===id)
    if(!final||final.sourceState!=='unchanged'||final.sourceRevision!==task.sourceRevision||final.start!==task.start||final.end!==task.end||final.selectedText!==task.selectedText)throw new Error('PROMPT_SOURCE_CHANGED')
    const current=writer.currentDocument()
    if(!current||current.projectId!==before.projectId||current.work.documentId!==before.work.documentId||writer.composing.current)throw new Error('PROMPT_SCOPE_INVALID')
    writer.acceptMergeWork(work!,task.chapterId)
    setPanel(undefined);writer.markHistoryDialog(false);enterChapter();setJump(destination)
   }catch(error){failure=error;throw new Error(promptError(error))}
  })
  if(!ok)throw failure??new Error('当前输入尚未确认保存，已保留当前文稿。')
 }
 useLayoutEffect(()=>{
  if(!jump||writer.busy)return
  const frame=requestAnimationFrame(()=>{
   if(!sameScope(currentScope,jump.task)||writer.work?.revision!==jump.task.sourceRevision||writer.composing.current||document.querySelector('dialog[open]')||!revealPrompt(writer.field.current,jump))writer.fail('源文或视图已变化，未自动选择旧文字。已冻结提示词仍保留。')
   setJump(undefined)
  });return()=>cancelAnimationFrame(frame)
 },[jump,writer.busy,writer.project?.id,writer.work?.documentId,writer.chapter?.id,writer.view])
 const dialog=panel?<PromptTasksDialog source={panel.source} label={panel.label} draft={panel.draft} api={api} active={active} notice={writer.message} onNew={create} onClose={close} onLocate={locate}/>:null
 return {open,visible:!!panel,dialog}
}
