export interface Selection {start:number;end:number;direction?:'forward'|'backward'|'none'}
export interface Patch {start:number;removed:string;inserted:string}
interface Edit extends Patch {before:Selection;after:Selection;pane:string;kind:string;at:number}
export function difference(before:string,after:string):Patch {
 let start=0,oldEnd=before.length,newEnd=after.length
 while(start<oldEnd&&start<newEnd&&before[start]===after[start])start++
 if(start>0&&/[\uD800-\uDBFF]/.test(before[start-1]))start--
 while(oldEnd>start&&newEnd>start&&before[oldEnd-1]===after[newEnd-1]){oldEnd--;newEnd--}
 if(oldEnd<before.length&&/[\uDC00-\uDFFF]/.test(before[oldEnd])){oldEnd++;newEnd++}
 return {start,removed:before.slice(start,oldEnd),inserted:after.slice(start,newEnd)}
}
export function mapOffset(offset:number,patch:Patch){
 return offset<=patch.start?offset:offset>=patch.start+patch.removed.length?offset+patch.inserted.length-patch.removed.length:patch.start+patch.inserted.length
}
// Transient edits only, shared by every linked view. No saver or persistence.
// Bound retained deltas to 4 MiB of UTF-16 text and 64 operations.
export class LinkedHistory {
 private entries:Edit[]=[];private cursor=0
 constructor(private budget=2_097_152,private limit=64){}
 clear(){this.entries=[];this.cursor=0}
 record(before:string,after:string,pane:string,kind:string,selection:Selection,result:Selection,at=Date.now()){
  if(before===after)return
  this.entries.splice(this.cursor)
  const patch=difference(before,after),last=this.entries.at(-1)
  if(last&&last.kind==='composition'&&['insertCompositionText','insertFromComposition'].includes(kind)&&last.pane===pane&&at-last.at<750&&patch.start>=last.start&&patch.start+patch.removed.length<=last.start+last.inserted.length){const offset=patch.start-last.start;last.inserted=last.inserted.slice(0,offset)+patch.inserted+last.inserted.slice(offset+patch.removed.length);last.after=result;last.at=at}
  else if(last&&kind==='insertText'&&last.kind===kind&&last.pane===pane&&at-last.at<750&&!patch.removed&&!last.removed&&patch.start===last.start+last.inserted.length){last.inserted+=patch.inserted;last.after=result;last.at=at}
  else this.entries.push({...patch,pane,kind,before:selection,after:result,at})
  let size=this.entries.reduce((n,e)=>n+e.removed.length+e.inserted.length,0)
  while(this.entries.length&&(size>this.budget||this.entries.length>this.limit)){const removed=this.entries.shift()!;size-=removed.removed.length+removed.inserted.length}
  this.cursor=this.entries.length
 }
 step(text:string,redo=false):{text:string;selection:Selection}|undefined {
  const entry=this.entries[redo?this.cursor:this.cursor-1];if(!entry)return
  const removed=redo?entry.removed:entry.inserted,inserted=redo?entry.inserted:entry.removed
  if(text.slice(entry.start,entry.start+removed.length)!==removed){this.clear();return}
  this.cursor+=redo?1:-1
  return {text:text.slice(0,entry.start)+inserted+text.slice(entry.start+removed.length),selection:redo?entry.after:entry.before}
 }
}
