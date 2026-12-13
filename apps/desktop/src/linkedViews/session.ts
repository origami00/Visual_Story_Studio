import {LinkedHistory,type Selection} from './history'
export interface Source {projectId:string;workId:string;documentId:string;chapterId:string;view:number;revision:number;text:string}
interface Binding {pane:string;area:HTMLTextAreaElement;source:Source;selection?:Selection;kind:string}
interface Host {
 field:{current:HTMLTextAreaElement|null};current:()=>Source|undefined;blocked:()=>boolean
 change:(text:string)=>void;composition:(active:boolean)=>void;notice:(text:string)=>void;changed:()=>void
 restore:(area:HTMLTextAreaElement,text:string,selection:Selection)=>void
}
const sameTarget=(a:Source,b:Source)=>a.projectId===b.projectId&&a.workId===b.workId&&a.documentId===b.documentId&&a.chapterId===b.chapterId&&a.view===b.view
const same=(a:Source,b:Source)=>sameTarget(a,b)&&a.revision===b.revision&&a.text===b.text
const selection=(area:HTMLTextAreaElement):Selection=>({start:area.selectionStart,end:area.selectionEnd,direction:area.selectionDirection})
const visible=(area:HTMLTextAreaElement)=>area.isConnected&&area.clientWidth>0&&!area.closest('[hidden],[inert]')
export class LinkedSession {
 private bindings=new Map<HTMLTextAreaElement,Binding>()
 private source?:Source
 private owner?:HTMLTextAreaElement
 private compositionStart?:{text:string;selection:Selection;pane:string}
 private history=new LinkedHistory()
 private enabled=false
 activePane='script'
 constructor(private host:Host){}
 private current(){
  const source=this.host.current();if(!source)return
  if(!this.source||!sameTarget(source,this.source)){
   const changed=this.activePane!=='script'
   this.history.clear();this.owner=undefined;this.compositionStart=undefined;this.activePane='script';if(changed)this.host.changed()
  }else if(source.text!==this.source.text)this.history.clear()
  this.source=source;return source
 }
 enable(){this.current();this.enabled=true}
 reset(){this.enabled=false;this.history.clear()}
 get composing(){return !!this.owner}
 bind(pane:string,area:HTMLTextAreaElement,source:Source){this.bindings.set(area,{pane,area,source,kind:''});this.paint(area,source)}
 paint(area:HTMLTextAreaElement,source:Source){
  const binding=this.bindings.get(area);if(!binding)return
  binding.source=source;this.current()
  this.reconcile()
 }
 detach(area:HTMLTextAreaElement){
  this.bindings.delete(area)
  if(this.host.field.current===area){this.host.field.current=null;this.activePane='script';this.reconcile();this.host.changed()}
 }
 private reconcile(){
  const current=this.source
  const eligible=[...this.bindings.values()].filter(b=>current&&same(b.source,current)&&visible(b.area))
  const next=this.owner?this.bindings.get(this.owner):eligible.find(b=>b.pane===this.activePane)??eligible.find(b=>b.pane==='script')??eligible[0]
  if(next&&(!this.host.blocked()||this.host.field.current===next.area)){
   if(this.activePane!==next.pane){this.activePane=next.pane;this.host.changed()}
   this.host.field.current=next.area
  }
  for(const binding of this.bindings.values())binding.area.readOnly=this.host.blocked()||binding.area!==this.host.field.current||!!current&&!same(binding.source,current)||!!this.owner&&this.owner!==binding.area
 }
 activate(area:HTMLTextAreaElement){
  const current=this.current(),binding=this.bindings.get(area)
  if(this.owner&&this.owner!==area){this.owner.focus({preventScroll:true});return false}
  if(!binding||!current||!same(binding.source,current)||!visible(area)||this.host.blocked())return false
  const changed=this.activePane!==binding.pane||this.host.field.current!==area
  this.activePane=binding.pane;this.host.field.current=area;this.reconcile();if(changed)this.host.changed();return true
 }
 focusPane(pane:string){const binding=[...this.bindings.values()].find(b=>b.pane===pane);if(!binding||!this.activate(binding.area))return false;binding.area.focus({preventScroll:true});return true}
 beforeInput(area:HTMLTextAreaElement,kind:string){
  if(!this.activate(area)){this.host.notice('该视图已变化或输入尚未完成，已停止旧视图写入。请回到当前正文后重试。');return false}
  const binding=this.bindings.get(area)!
  binding.kind=kind;binding.selection=selection(area)
  if(this.enabled&&(kind==='historyUndo'||kind==='historyRedo')){this.undo(area,kind==='historyRedo');return false}
  return true
 }
 edit(area:HTMLTextAreaElement,text:string,kind?:string){
  if(!this.activate(area))return false
  const binding=this.bindings.get(area)!,before=this.source!.text
  if(this.enabled&&!this.owner)this.history.record(before,text,binding.pane,kind||binding.kind,binding.selection??selection(area),selection(area))
  this.host.change(text)
  const current=this.host.current();if(current){this.source=current;binding.source=current}
  binding.selection=undefined;binding.kind='';return true
 }
 composition(area:HTMLTextAreaElement,active:boolean){
  if(active){
   if(!this.activate(area))return
   this.owner=area;this.compositionStart={text:this.source!.text,selection:selection(area),pane:this.activePane};this.host.composition(true)
  }else{
   if(this.owner!==area)return
   const start=this.compositionStart
   this.edit(area,area.value)
   this.host.composition(false)
   const current=this.host.current()
   if(this.enabled&&start&&current)this.history.record(start.text,current.text,start.pane,'composition',start.selection,selection(area))
   this.owner=undefined;this.compositionStart=undefined
   if(current)this.source=current
  }
  this.reconcile();this.host.changed()
 }
 key(area:HTMLTextAreaElement,event:{code:string;ctrlKey:boolean;metaKey:boolean;altKey:boolean;shiftKey:boolean;isComposing:boolean}){
  if((this.owner||event.isComposing)&&(event.ctrlKey||event.metaKey)&&['KeyS','KeyF','KeyH'].includes(event.code))return true
  if(this.owner||event.isComposing||!this.enabled||event.altKey||!(event.ctrlKey||event.metaKey)||!['KeyZ','KeyY'].includes(event.code))return false
  if(!event.isComposing&&!this.owner)this.undo(area,event.code==='KeyY'||event.shiftKey)
  return true
 }
 private undo(area:HTMLTextAreaElement,redo:boolean){
  if(!this.activate(area)||this.owner)return
  const result=this.history.step(this.source!.text,redo)
  if(!result){this.host.notice(redo?'本次联动会话没有可重做的修改。':'本次联动会话没有可撤销的修改。');return}
  this.host.change(result.text)
  const current=this.host.current();if(current){this.source=current;this.bindings.get(area)!.source=current}
  this.host.field.current=null;area.readOnly=true
  this.host.restore(area,result.text,result.selection)
 }
}
