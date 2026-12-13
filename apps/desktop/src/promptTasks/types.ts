export interface PromptScope {projectId:string;workId:string;documentId:string}
export interface PromptSelection extends PromptScope {
 chapterId:string;chapterTitle:string;expectedRevision:number;start:number;end:number;selectedText:string
}
export interface PromptTask extends PromptScope {
 id:string;chapterId:string;chapterTitle:string;sourceRevision:number;start:number;end:number
 selectedText:string;taskType:string;promptText:string;createdAt:number
 sourceState:'unchanged'|'changed'|'unavailable'
}
export interface PromptDirectory extends PromptScope {tasks:PromptTask[]}
export interface CreatePromptRequest extends Omit<PromptSelection,'chapterTitle'> {
 commandId:string;taskType:string;promptText:string
}
export interface CreatePromptReply {directory:PromptDirectory;id:string;replayed:boolean}
export interface PromptApi {
 directory(scope:PromptScope):Promise<PromptDirectory>
 create(request:CreatePromptRequest):Promise<CreatePromptReply>
}
export function sameScope(left:PromptScope|null|undefined,right:PromptScope):boolean {
 return !!left&&left.projectId===right.projectId&&left.workId===right.workId&&left.documentId===right.documentId
}
