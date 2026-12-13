import {editorText} from '../lineEndings'
import type {Work} from '../native'
import type {PromptTask,PromptScope} from './types'
import {sameScope} from './types'
import {scalarBoundary} from './model'
export interface PromptDestination {task:PromptTask;text:string}
export function promptDestination(work:Work|undefined,scope:PromptScope,task:PromptTask):PromptDestination {
 const chapter=work?.chapters.find(ch=>ch.id===task.chapterId&&!ch.archived)
 if(!sameScope(task,scope)||task.sourceState!=='unchanged'||!work||work.id!==task.workId||work.documentId!==task.documentId||work.revision!==task.sourceRevision||!chapter)throw new Error('PROMPT_SOURCE_CHANGED')
 const text=editorText(chapter.text)
 if(!task.selectedText||!scalarBoundary(text,task.start)||!scalarBoundary(text,task.end)||text.slice(task.start,task.end)!==task.selectedText)throw new Error('PROMPT_SOURCE_CHANGED')
 return {task,text}
}
export function revealPrompt(area:HTMLTextAreaElement|null,target:PromptDestination):boolean {
 const {task,text}=target
 if(!area?.isConnected||!area.clientWidth||area.disabled||area.closest('[inert]')||area.dataset.document!==task.chapterId||area.value!==text||text.slice(task.start,task.end)!==task.selectedText)return false
 area.focus({preventScroll:true});if(document.activeElement!==area)return false
 area.setSelectionRange(task.start,task.end,'backward')
 const mirror=area.parentElement?.querySelector<HTMLElement>('.prose.mirror')
 if(mirror){const ruler=mirror.cloneNode(false) as HTMLElement;ruler.style.width=area.clientWidth+'px';const node=document.createTextNode(text);ruler.append(node);mirror.after(ruler)
  try{const range=document.createRange();range.setStart(node,task.start);range.setEnd(node,task.end);area.scrollTop=Math.max(0,range.getBoundingClientRect().top-ruler.getBoundingClientRect().top-area.clientHeight*.3)}finally{ruler.remove()}
 }
 return true
}
