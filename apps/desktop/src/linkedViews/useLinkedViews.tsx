import {useLayoutEffect,useRef,useState,type RefObject} from 'react'
import {Manuscript,type ManuscriptControl} from '../Manuscript'
import type {Writer} from '../useWriter'
import {editorText} from '../lineEndings'
import {LinkedSession,type Source} from './session'
export function useLinkedViews(writer:Writer){
 const latest=useRef(writer);latest.current=writer
 const [,render]=useState(0),[linked,setLinked]=useState<Set<string>>(()=>new Set())
 const [session]=useState(()=>new LinkedSession({
  field:writer.field,
  current:()=>{const w=latest.current,current=w.currentDocument();if(!current)return;const chapter=current.work.chapters.find(c=>c.id===current.chapterId&&!c.archived);if(!chapter)return;return {projectId:current.projectId,workId:current.work.id,documentId:current.work.documentId,chapterId:chapter.id,view:current.view,revision:current.work.revision,text:editorText(chapter.text)}},
  blocked:()=>!!latest.current.busy||!!latest.current.blockedExit||!!document.querySelector('dialog[open]'),
  change:(text,range,kind)=>latest.current.change(text,range,kind),composition:active=>latest.current.composition(active),notice:message=>latest.current.notice(message),changed:()=>render(n=>n+1),
  restore:(area,text,selection)=>{const top=area.scrollTop;requestAnimationFrame(()=>{if(area.isConnected&&area.value===text&&latest.current.field.current===area&&!latest.current.composing.current){area.focus({preventScroll:true});area.setSelectionRange(selection.start,selection.end,selection.direction);area.scrollTop=top}})},
 }))
 const primary=useRef<HTMLTextAreaElement>(null)
 useLayoutEffect(()=>{setLinked(new Set());session.reset()},[writer.project?.id,writer.work?.documentId])
 function toggle(id:string){if(latest.current.composing.current||latest.current.busy)return;session.enable();setLinked(previous=>{const next=new Set(previous);next.has(id)?next.delete(id):next.add(id);return next})}
 const work=writer.work!,chapter=writer.chapter!
 const source:Source={projectId:writer.project!.id,workId:work.id,documentId:work.documentId,chapterId:chapter.id,view:writer.view,revision:work.revision,text:editorText(chapter.text)}
 return {session,primary,linked,toggle,source,activePane:session.activePane,composing:session.composing}
}
interface Props {session:LinkedSession;source:Source;pane:string;field:RefObject<HTMLTextAreaElement|null>;fontSize:number;layoutKey:string;onCursor:(cursor:{line:number;column:number;selected:number})=>void;label?:string}
export function SessionManuscript({session,source,pane,field,fontSize,layoutKey,onCursor,label='正文'}:Props){
 useLayoutEffect(()=>{const area=field.current!;session.bind(pane,area,source);return()=>session.detach(area)},[session,field,source.chapterId,source.view])
 useLayoutEffect(()=>{if(field.current)session.paint(field.current,source)})
 const control:ManuscriptControl={ownsComposition:area=>session.ownsComposition(area),activate:area=>session.activate(area),beforeInput:(area,kind)=>session.beforeInput(area,kind),change:(area,value,kind)=>{session.edit(area,value,kind)},key:(area,event)=>session.key(area,event)}
 return <Manuscript key={source.view} id={source.chapterId} view={source.view} field={field} value={source.text} fontSize={fontSize}
  label={label} control={control} onChange={()=>{}} onComposition={active=>{if(field.current)session.composition(field.current,active)}} onCursor={onCursor} layoutKey={layoutKey}/>
}
