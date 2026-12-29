import type { Chapter, Project, Work } from '../native'
import { editorText } from '../lineEndings'
import { revealSelection } from '../reader/destinations'
import type { SearchNavigationTarget as Target } from './navigation'
import { revealRange, revealTextarea } from './reveal'
export function proseLocation(project:Project,target:Target):{work:Work;chapter:Chapter}{
 if(target.projectId!==project.id||!['text','document','chapter'].includes(target.kind)||target.context.variantId)throw new Error('此目标当前不能在正文编辑器中精确定位。可查看上下文或选择已支持的引用。')
 const documentId=target.kind==='document'?target.id:target.context.documentId
 if(target.context.screenplayKey||project.scripts?.some(row=>row.documentId===documentId))throw new Error('剧本段落不能在小说正文中打开，请重新搜索。')
 const work=project.works.find(row=>row.documentId===documentId)
 if(!work&&project.manuscriptDocuments?.some(row=>row.documentId===documentId))throw new Error('此文稿当前无法在普通正文编辑器中准确定位。可查看命中上下文，或从文稿菜单打开对应文稿。')
 if(!work||target.context.workId&&work.id!==target.context.workId||work.revision!==(target.context.documentRevision??target.revision))throw new Error('目标版本或文档身份已变化，请重新搜索。')
 const documentTitle = target.kind === 'document' && target.selection
 let name: string | undefined
 if (documentTitle) {
   // A work can own multiple manuscripts with different titles. Only the
   // native catalog names the document, never the work or its first chapter.
   const rows = project.manuscriptDocuments?.filter(row => row.documentId === target.id)
   if (target.context.documentId !== target.id || target.context.workId !== work.id ||
       target.context.documentRevision !== work.revision || target.revision !== work.revision ||
       target.occurrence != null || rows?.length !== 1 || rows[0].kind !== 'novel' || rows[0].workId !== work.id)
     throw new Error('无法核对文档标题与所属作品，请重新搜索。')
   name = rows[0].title
 }
 // A chapter search addresses a section. Its only standalone DocumentItem
 // is the stable ID that the manuscript editor uses, even after a reorder.
 const title = target.kind === 'chapter'
 if (title && (!work.sectioned || !target.context.chapterId || target.context.workId !== work.id ||
     target.revision !== work.revision || target.occurrence != null))
   throw new Error('无法核对章节与正文的对应关系，请重新搜索。')
 const id = title ? target.context.chapterId : target.id
 const chapter = work.chapters.find(row => !row.archived && (target.kind === 'document' || row.id === id))
 if(!chapter)throw new Error('目标章节已隐藏或归档。')
 if (target.selection) {
   const {field,start,end,text} = target.selection
   if (field !== (title || documentTitle ? 'title' : 'text') || !Number.isSafeInteger(start) || !Number.isSafeInteger(end) ||
       start < 0 || end <= start || end - start !== text.length ||
       editorText(name ?? (title ? chapter.title : chapter.text)).slice(start,end) !== text)
     throw new Error('无法核对命中文字位置，请重新搜索。')
 }
 return {work,chapter}
}
export function selectProse(area: HTMLTextAreaElement, target: Target, chapter: Chapter) {
  const span = target.selection
  if (span) {
    if (target.kind !== 'text' || target.id !== chapter.id || span.field !== 'text' ||
        span.end !== span.start + span.text.length || !revealSelection(area, {
          chapterId: chapter.id, editorText: editorText(chapter.text), start: span.start, quote: span.text,
        })) throw new Error('编辑器中的命中位置已经变化，请重新搜索。')
  } else {
    area.focus({ preventScroll: true })
    area.dispatchEvent(new Event('select', { bubbles: true }))
  }
}
export function selectEntity(target:Target):boolean{
 const id = target.kind === 'chapter' ? target.context.chapterId : target.id
 const owners=Array.from(document.querySelectorAll<HTMLElement>('[data-entity-kind][data-entity-id]')).filter(element=>{
   const data = element.dataset
   if (data.entityKind !== target.kind || data.entityId !== id) return false
   if (target.kind === 'contentVariant') {
     return target.occurrence == null ? data.searchField === 'title' :
       data.searchField === 'text' && data.blockId === target.context.blockId &&
       data.blockRevision === String(target.context.blockRevision)
   }
   return (data.entityOccurrence ?? '') === (target.occurrence ?? '')
 })
 const span=target.selection
 const owner=owners.find(element=>!span||element.dataset.searchField===span.field||Array.from(element.querySelectorAll<HTMLElement>('[data-search-field]')).some(field=>field.dataset.searchField===span.field))
 if(!owner || owner.closest('[hidden]'))return false
 const element=span?(owner.dataset.searchField===span.field?owner:Array.from(owner.querySelectorAll<HTMLElement>('[data-search-field]')).find(field=>field.dataset.searchField===span.field)!):owner
 for(let parent:HTMLElement|null=element;parent;parent=parent.parentElement)if(parent instanceof HTMLDetailsElement)parent.open=true
 const control=element instanceof HTMLInputElement||element instanceof HTMLTextAreaElement?element:undefined
 if(!control)element.tabIndex=-1
 element.focus({preventScroll:true});element.scrollIntoView({block:'center'});element.dataset.searchLocated='true'
 if(span){const raw=control?.value??element.textContent??'';if(editorText(raw).slice(span.start,span.end)!==span.text)throw new Error('当前显示的字段与命中已不一致，请重新搜索。')
  const rawAt=(units:number)=>{let i=0;for(let n=0;n<units&&i<raw.length;n++)i+=raw[i]==='\r'&&raw[i+1]==='\n'?2:1;return i}
  if (control) {
    control.setSelectionRange(rawAt(span.start), rawAt(span.end))
    if (control instanceof HTMLTextAreaElement) revealTextarea(control)
    return true
  }
  const walker=document.createTreeWalker(element,NodeFilter.SHOW_TEXT);const nodes:Text[]=[];for(let node=walker.nextNode();node;node=walker.nextNode())nodes.push(node as Text)
  const point=(offset:number):[Text,number]=>{for(const node of nodes){if(offset<=node.length)return[node,offset];offset-=node.length}throw new Error('当前字段尚未显示准确文字。')}
  const [start,from]=point(rawAt(span.start)),[end,to]=point(rawAt(span.end));const range=document.createRange();range.setStart(start,from);range.setEnd(end,to);const selection=window.getSelection();selection?.removeAllRanges();selection?.addRange(range)
  revealRange(element, range)
 }return true
}
