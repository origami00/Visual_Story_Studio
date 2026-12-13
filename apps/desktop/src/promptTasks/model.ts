import {editorText} from '../lineEndings'
import {sameScope,type PromptScope,type PromptSelection,type PromptTask,type PromptDirectory,type CreatePromptRequest,type PromptApi} from './types'
export const selectionLimit=20_000,promptLimit=40_000,typeLimit=100
export function scalars(value:string){let count=0;for(const _ of value)count++;return count}
export function scalarBoundary(value:string,index:number){
 return index>=0&&index<=value.length&&!(index>0&&index<value.length&&/[\uD800-\uDBFF]/.test(value[index-1])&&/[\uDC00-\uDFFF]/.test(value[index]))
}
export function selectionSnapshot(source:Omit<PromptSelection,'start'|'end'|'selectedText'>,raw:string,start:number,end:number):PromptSelection {
 const value=editorText(raw)
 if(!Number.isSafeInteger(start)||!Number.isSafeInteger(end)||start>end||!scalarBoundary(value,start)||!scalarBoundary(value,end))throw new Error('PROMPT_SELECTION_INVALID')
 const selectedText=value.slice(start,end)
 if(selectedText.includes('\0')||/\p{Cs}/u.test(selectedText))throw new Error('PROMPT_SELECTION_INVALID')
 if(scalars(selectedText)>selectionLimit)throw new Error('选区最多包含 20,000 个字符，请缩小选区。')
 return Object.freeze({...source,start,end,selectedText})
}
export function openingSnapshot(source:Omit<PromptSelection,'start'|'end'|'selectedText'>,raw:string,start:number,end:number,mode:'create'|'review'):PromptSelection {
 try{const snapshot=selectionSnapshot(source,raw,start,end);if(snapshot.selectedText.trim())return snapshot;if(mode==='create')throw new Error('请先在当前章节选择非空白文字，再生成提示任务。')}
 catch(error){if(mode==='create')throw error}
 return Object.freeze({...source,start:0,end:0,selectedText:''})
}
export function defaultPrompt(source:PromptSelection){return '请根据以下选区提供写作建议，保留原意和已有事实：\n\n'+source.selectedText}
export function validateFields(taskType:string,promptText:string):string {
 if(!taskType.trim()||scalars(taskType.trim())>typeLimit||/[\p{Cc}\p{Cs}]/u.test(taskType))return '任务类型需为 1–100 个字符的短文本。'
 if(!promptText.trim()||scalars(promptText)>promptLimit||/[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F-\u009F]/u.test(promptText)||/\p{Cs}/u.test(promptText))return '完整提示词需为 1–40,000 个字符，且不能含有无效字符。'
 return ''
}
export function checkedDirectory(value:PromptDirectory,scope:PromptScope):PromptDirectory {
 if(!sameScope(value,scope)||!Array.isArray(value.tasks))throw new Error('PROMPT_SCOPE_INVALID')
 const ids=new Set<string>()
 for(const task of value.tasks){
  if(!sameScope(task,scope)||!task.id||ids.has(task.id)||!['unchanged','changed','unavailable'].includes(task.sourceState)||typeof task.promptText!=='string'||typeof task.selectedText!=='string')throw new Error('无法核对提示任务目录，请重新读取。')
  ids.add(task.id)
 }
 return value
}
const rejected=new Set(['PROMPT_SELECTION_INVALID','PROMPT_SOURCE_CHANGED','PROMPT_TASK_INVALID','PROMPT_SCOPE_INVALID'])
export class PromptDraft {
 readonly source:PromptSelection
 taskType='写作建议'
 promptText:string
 phase:'editing'|'saving'|'uncertain'|'saved'='editing'
 saved?:PromptTask
 directory?:PromptDirectory
 error:unknown
 private attempt?:CreatePromptRequest
 private pending?:Promise<PromptTask>
 constructor(source:PromptSelection,private key:()=>string=()=>crypto.randomUUID()){
  if(!source.selectedText.trim()||scalars(source.selectedText)>selectionLimit)throw new Error('PROMPT_SELECTION_INVALID')
  this.source=Object.freeze({...source});this.promptText=defaultPrompt(source)
 }
 get dirty(){return this.phase!=='saved'}
 get editable(){return this.phase==='editing'}
 update(field:'taskType'|'promptText',value:string){
  if(!this.editable)return false
  if(this[field]!==value){this[field]=value;this.attempt=undefined;this.error=undefined}
  return true
 }
 save(api:PromptApi):Promise<PromptTask>{
  if(this.pending)return this.pending
  if(this.saved)return Promise.resolve(this.saved)
  const error=validateFields(this.taskType,this.promptText)
  if(error)return Promise.reject(new Error(error))
  if(!this.attempt){const {chapterTitle:_,...source}=this.source;this.attempt=Object.freeze({...source,taskType:this.taskType.trim(),promptText:this.promptText,commandId:this.key()})}
  const request=this.attempt
  this.phase='saving';this.error=undefined
  const operation=(async()=>{
   try{
    const reply=await Promise.resolve().then(()=>api.create(request))
    let directory:PromptDirectory
    try{directory=checkedDirectory(reply.directory,this.source)}catch{throw new Error('MIGRATION_COMMIT_UNKNOWN')}
    const task=directory.tasks.find(task=>task.id===reply.id)
    if(typeof reply.replayed!=='boolean'||!task||task.chapterId!==request.chapterId||task.sourceRevision!==request.expectedRevision||task.start!==request.start||task.end!==request.end||task.selectedText!==request.selectedText||task.taskType!==request.taskType||task.promptText!==request.promptText)throw new Error('MIGRATION_COMMIT_UNKNOWN')
    this.saved=task;this.directory=directory;this.phase='saved';return task
   }catch(error){this.error=error;this.phase=rejected.has(error instanceof Error?error.message:String(error))?'editing':'uncertain';throw error}
   finally{this.pending=undefined}
  })()
  this.pending=operation;return operation
 }
}
