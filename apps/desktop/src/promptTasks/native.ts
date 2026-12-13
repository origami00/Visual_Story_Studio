import {invoke} from '@tauri-apps/api/core'
import type {PromptApi,PromptDirectory,CreatePromptReply} from './types'
export const promptApi:PromptApi={
 directory:({projectId,documentId})=>invoke<PromptDirectory>('prompt_task_directory',{projectId,documentId}),
 create:request=>invoke<CreatePromptReply>('create_prompt_task',{request}),
}
const errors:Record<string,string>={
 PROMPT_SELECTION_INVALID:'选区无效。请在当前章节重新选择完整文字；草稿仍保留。',
 PROMPT_SOURCE_CHANGED:'源文已变化，未保存此任务。请先复制草稿，再回到正文重新选择。',
 PROMPT_TASK_INVALID:'任务类型或提示词不符合限制，草稿仍保留。',
 PROMPT_SCOPE_INVALID:'原文稿已不可用或作用域变化，草稿仍保留。',
 MIGRATION_COMMIT_UNKNOWN:'保存结果尚未确认。已保留本次请求，请核对并重试。',
 MIGRATION_SQL_FAILED:'暂时无法保存。请保留草稿，核对并重试。',
 COMMAND_PERMISSION_DENIED:'当前无法写入原文稿，草稿仍保留。',
}
export function promptError(error:unknown):string {
 const value=error instanceof Error?error.message:String(error)
 return errors[value]??(/[\u3400-\u9fff]/u.test(value)?value:'暂时无法完成操作，草稿仍保留。请重试或复制保留。')
}
