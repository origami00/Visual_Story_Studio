import { editorText } from '../lineEndings'
import type { ReadingMark } from '../proseStyle'
import type { Target } from './api'

// A one-time projection for the selected chapter. Do not store this in
// templates, keyboard preferences or portable WorkspaceLayout snapshots.
export type Resume = { paragraph:number; permille:number; textSha256:string }
export type ReadingTransfer = (mark:ReadingMark,move:boolean)=>Promise<void>

export async function resumePosition(target:Target,text:string,mark:ReadingMark):Promise<Resume>{
  const normalized=editorText(text)
  const {paragraph,fraction}=mark
  if(mark.id!==target.chapterId || !Number.isSafeInteger(paragraph) || paragraph< -1 ||
     !Number.isFinite(fraction) || fraction<0 || fraction>1 ||
     !lineOffsets(normalized,paragraph)) throw new Error('无法确认正在阅读的章节位置。')
  const bytes=new TextEncoder().encode(normalized)
  const digest=await crypto.subtle.digest('SHA-256',bytes)
  const textSha256=Array.from(new Uint8Array(digest),n=>n.toString(16).padStart(2,'0')).join('')
  return {paragraph,permille:Math.round(fraction*1000),textSha256}
}

export function lineOffsets(text:string,paragraph:number):[number,number]|undefined{
  if(!Number.isSafeInteger(paragraph)||paragraph< -1)return
  if(paragraph===-1)return [0,0]
  let start=0
  for(let index=0;index<paragraph;index++){
    const end=text.indexOf('\n',start)
    if(end<0)return
    start=end+1
  }
  const end=text.indexOf('\n',start)
  return [start,end<0?text.length:end]
}

// The live reader uses paragraphs, the secondary view one plain text node.
// Derive a Range in DOM UTF-16 units instead of cloning a second paragraph tree.
export function resumeReading(container:HTMLElement,position:Resume,text:string){
  if(position.paragraph<0 || !text){container.scrollTop=0;return}
  const content=container.querySelector('article')?.firstChild
  const visible=editorText(text)
  const offsets=lineOffsets(visible,position.paragraph)
  if(!offsets || !content || content.nodeType!==Node.TEXT_NODE || content.textContent!==visible)
    throw new Error('无法核实辅助窗口的阅读位置，原面板已保留。')
  const [start,end]=offsets
  const span=document.createRange()
  span.setStart(content,start)
  // Include the newline when targeting a blank paragraph.
  span.setEnd(content,start===end?Math.min(visible.length,start+1):end)
  const box=span.getBoundingClientRect()
  if(!box.height && start===visible.length) {container.scrollTop=container.scrollHeight;return}
  if(!box.height) throw new Error('无法定位辅助窗口中的原段落，原面板已保留。')
  container.scrollTop+=box.top-container.getBoundingClientRect().top-container.clientTop+
    box.height*position.permille/1000
}
