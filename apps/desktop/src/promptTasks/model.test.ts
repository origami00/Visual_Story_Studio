import {describe,it,expect} from 'vitest'
import {PromptDraft,checkedDirectory,selectionSnapshot,openingSnapshot,validateFields,scalars} from './model'
import type {PromptSelection,PromptApi,CreatePromptRequest,PromptTask} from './types'
const scope={projectId:'project-a',workId:'work-a',documentId:'document-a'}
const source:PromptSelection={...scope,chapterId:'item-a',chapterTitle:'第一章',expectedRevision:3,start:3,end:5,selectedText:'灯塔'}
function reply(request:CreatePromptRequest,overrides:Partial<PromptTask>={}){return {id:'task-a',replayed:false,directory:{...scope,tasks:[{...scope,id:'task-a',chapterId:request.chapterId,chapterTitle:'第一章',sourceRevision:request.expectedRevision,start:request.start,end:request.end,selectedText:request.selectedText,taskType:request.taskType,promptText:request.promptText,createdAt:1,sourceState:'unchanged' as const,...overrides}]}}}
describe('prompt source selection',()=>{
 it('uses the LF UTF-16 view across mixed newlines and astral characters',()=>{
  const {start:_,end:__,selectedText:___,...binding}=source
  expect(selectionSnapshot(binding,'🌊\r\n灯塔\r远处',3,5).selectedText).toBe('灯塔')
  expect(()=>selectionSnapshot(binding,'🌊灯塔',1,3)).toThrow('PROMPT_SELECTION_INVALID')
 })
 it('counts scalars rather than UTF-16 units at the authored limits',()=>{
  expect(scalars('🌊'.repeat(20_000))).toBe(20_000)
  expect(validateFields('🌊'.repeat(100),'🌊'.repeat(40_000))).toBe('')
  expect(validateFields('🌊'.repeat(101),'提示')).not.toBe('')
  expect(validateFields('任务','🌊'.repeat(40_001))).not.toBe('')
 })
 it('rejects a foreign directory and mixed-work rows',()=>{
  const value=reply({...source,commandId:'key',taskType:'任务',promptText:'提示'}).directory
  expect(()=>checkedDirectory({...value,workId:'work-b'},scope)).toThrow()
  expect(()=>checkedDirectory({...value,tasks:[{...value.tasks[0],documentId:'document-b'}]},scope)).toThrow()
 })
})
describe('frozen prompt draft',()=>{
 it('coalesces double submit and validates the frozen native echo',async()=>{
  const draft=new PromptDraft(source,()=> 'same-key');draft.update('promptText','作者完整提示\n灯塔')
  let finish!:(value:ReturnType<typeof reply>)=>void;const calls:CreatePromptRequest[]=[]
  const api:PromptApi={directory:async()=>({...scope,tasks:[]}),create:r=>{calls.push(r);return new Promise(resolve=>finish=resolve)}}
  const first=draft.save(api),second=draft.save(api);expect(first).toBe(second);await Promise.resolve();expect(calls).toHaveLength(1)
  expect(draft.update('promptText','保存途中变更')).toBe(false)
  finish(reply(calls[0]));await first;expect(draft.saved?.promptText).toBe('作者完整提示\n灯塔');expect(draft.dirty).toBe(false)
  expect(draft.update('promptText','重写冻结内容')).toBe(false)
 })
 it('replays exactly the same payload and command after an uncertain commit',async()=>{
  let key=0;const draft=new PromptDraft(source,()=>String(++key));const calls:CreatePromptRequest[]=[]
  const api:PromptApi={directory:async()=>({...scope,tasks:[]}),create:async r=>{calls.push(r);if(calls.length===1)throw 'MIGRATION_COMMIT_UNKNOWN';return {...reply(r),replayed:true}}}
  await expect(draft.save(api)).rejects.toBe('MIGRATION_COMMIT_UNKNOWN');const before=draft.promptText
  expect(draft.phase).toBe('uncertain');expect(draft.update('promptText','不能更换未知请求')).toBe(false)
  await draft.save(api);expect(calls[1]).toBe(calls[0]);expect(key).toBe(1);expect(draft.saved?.promptText).toBe(before)
 })
 it('keeps the draft after a known rejection and allocates a new key only after author edits',async()=>{
  let key=0;const draft=new PromptDraft(source,()=>String(++key));const calls:CreatePromptRequest[]=[]
  const api:PromptApi={directory:async()=>({...scope,tasks:[]}),create:async r=>{calls.push(r);if(calls.length<3)throw 'PROMPT_TASK_INVALID';return reply(r)}}
  await expect(draft.save(api)).rejects.toBe('PROMPT_TASK_INVALID');await expect(draft.save(api)).rejects.toBe('PROMPT_TASK_INVALID');expect(calls[0]).toBe(calls[1])
  draft.update('promptText','修订的完整提示词');await draft.save(api);expect(calls[2].commandId).not.toBe(calls[1].commandId)
 })
 it('does not replace the draft with a mismatched or foreign saved task',async()=>{
  const draft=new PromptDraft(source,()=> 'key');const text=draft.promptText
  const api:PromptApi={directory:async()=>({...scope,tasks:[]}),create:async r=>reply(r,{promptText:'另一个请求的正文'})}
  await expect(draft.save(api)).rejects.toThrow('MIGRATION_COMMIT_UNKNOWN');expect(draft.phase).toBe('uncertain');expect(draft.promptText).toBe(text)
 })
 it('reviews a frozen prompt even when the native source is changed or unavailable',async()=>{
  const draft=new PromptDraft(source,()=> 'key');draft.update('promptText','作者冻结的完整提示词')
  const api:PromptApi={directory:async()=>({...scope,tasks:[]}),create:async r=>reply(r,{sourceState:'changed'})}
  await draft.save(api);expect(draft.saved?.sourceState).toBe('changed');expect(draft.saved?.promptText).toBe('作者冻结的完整提示词')
 })
})
it('keeps an untrusted returned scope uncertain rather than authorizing a new payload',async()=>{
 const draft=new PromptDraft(source,()=> 'key')
 const api:PromptApi={directory:async()=>({...scope,tasks:[]}),create:async r=>{const result=reply(r);return {...result,directory:{...result.directory,workId:'other'}}}}
 await expect(draft.save(api)).rejects.toThrow('MIGRATION_COMMIT_UNKNOWN')
 expect(draft.phase).toBe('uncertain');expect(draft.update('promptText','new')).toBe(false)
})
it('recovers a synchronously rejected adapter with the exact same request',async()=>{
 let count=0;const draft=new PromptDraft(source,()=> 'key')
 const api:PromptApi={directory:async()=>({...scope,tasks:[]}),create:r=>{if(++count===1)throw new Error('transport stopped');return Promise.resolve(reply(r))}}
 await expect(draft.save(api)).rejects.toThrow('transport stopped');await draft.save(api);expect(count).toBe(2)
})
it('rejects isolated UTF-16 surrogate code units',()=>{
 const {start:_,end:__,selectedText:___,...binding}=source
 expect(()=>selectionSnapshot(binding,'\uD800',0,1)).toThrow('PROMPT_SELECTION_INVALID')
 expect(validateFields('任务','\uD800')).not.toBe('')
})

it('opens history independently of an oversized or whitespace editor selection',()=>{
 const {start:_,end:__,selectedText:___,...binding}=source
 const long='灯'.repeat(20_001)
 expect(openingSnapshot(binding,long,0,long.length,'review').selectedText).toBe('')
 expect(()=>openingSnapshot(binding,long,0,long.length,'create')).toThrow()
 expect(openingSnapshot(binding,' \t\n',0,3,'review').selectedText).toBe('')
 expect(()=>openingSnapshot(binding,' \t\n',0,3,'create')).toThrow()
})
it('accepts only line feed, carriage return and tab among prompt control characters',()=>{
 expect(validateFields('任务','提示\n\r\t')).toBe('')
 for(const control of ['\0','\b','\v','\f','\u001b','\u007f','\u0085'])expect(validateFields('任务','提示'+control)).not.toBe('')
})
