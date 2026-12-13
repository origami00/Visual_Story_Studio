import {expect,it} from 'vitest'
import {promptDestination} from './navigation'
import type {Work} from '../native'
import type {PromptTask} from './types'
const scope={projectId:'p',workId:'w',documentId:'secondary'}
const work:Work={id:'w',documentId:'secondary',title:'同名作品',revision:4,updatedAt:1,sectioned:false,chapters:[{id:'item',title:'同名章',text:'🌊\r\n灯塔\r尾声',archived:false,updatedAt:1}]}
const task:PromptTask={...scope,id:'task',chapterId:'item',chapterTitle:'同名章',sourceRevision:4,start:3,end:5,selectedText:'灯塔',taskType:'建议',promptText:'冻结的完整提示词',createdAt:1,sourceState:'unchanged'}
it('verifies the exact secondary document and LF UTF-16 span',()=>{
 expect(promptDestination(work,scope,task).text).toBe('🌊\n灯塔\n尾声')
 expect(()=>promptDestination({...work,documentId:'primary'},scope,task)).toThrow('PROMPT_SOURCE_CHANGED')
})
it('never searches for another occurrence or another same-name item',()=>{
 expect(()=>promptDestination(work,scope,{...task,start:0,end:2})).toThrow('PROMPT_SOURCE_CHANGED')
 expect(()=>promptDestination({...work,chapters:[{...work.chapters[0],id:'other'}]},scope,task)).toThrow('PROMPT_SOURCE_CHANGED')
})
it('rejects changed revisions even when the selected text still matches',()=>{
 expect(()=>promptDestination({...work,revision:5},scope,task)).toThrow('PROMPT_SOURCE_CHANGED')
 for(const state of ['changed','unavailable'] as const)expect(()=>promptDestination(work,scope,{...task,sourceState:state})).toThrow('PROMPT_SOURCE_CHANGED')
})
it('rejects a foreign work and archived chapter',()=>{
 expect(()=>promptDestination(work,scope,{...task,workId:'another'})).toThrow('PROMPT_SOURCE_CHANGED')
 expect(()=>promptDestination({...work,chapters:[{...work.chapters[0],archived:true}]},scope,task)).toThrow('PROMPT_SOURCE_CHANGED')
})
