import {LinkedHistory,type Selection} from './history'
export interface Source {projectId:string;workId:string;documentId:string;chapterId:string;view:number;revision:number;text:string}
interface Binding {pane:string;area:HTMLTextAreaElement;source:Source;selection?:Selection;kind:string}
interface Host {
 field:{current:HTMLTextAreaElement|null};current:()=>Source|undefined;blocked:()=>boolean
 change:(text:string,range?:Selection,kind?:string)=>void;composition:(active:boolean)=>void;notice:(text:string)=>void;changed:()=>void
 restore:(area:HTMLTextAreaElement,text:string,selection:Selection)=>void
}
const sameTarget=(a:Source,b:Source)=>a.projectId===b.projectId&&a.workId===b.workId&&a.documentId===b.documentId&&a.chapterId===b.chapterId&&a.view===b.view
const same=(a:Source,b:Source)=>sameTarget(a,b)&&a.revision===b.revision&&a.text===b.text
const selection=(area:HTMLTextAreaElement):Selection=>({start:area.selectionStart,end:area.selectionEnd,direction:area.selectionDirection})
const matchesDOM=(area:HTMLTextAreaElement,source:Source)=>area.dataset.document===source.chapterId&&area.dataset.view===String(source.view)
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
  const source=this.host.current();if(!source){if(this.owner)this.finishComposition(this.owner,true);this.source=undefined;this.history.clear();this.host.field.current=null;return}
  if(!this.source||!sameTarget(source,this.source)){
   if(this.owner)this.finishComposition(this.owner,true)
   const changed=this.activePane!=='script'
   this.history.clear();this.enabled=[...this.bindings.values()].some(b=>b.pane!=='script');this.owner=undefined;this.compositionStart=undefined;this.activePane='script';if(changed)this.host.changed()
  }else if(source.text!==this.source.text)this.history.clear()
  this.source=source;return source
 }
 enable(){this.current();this.enabled=true}
 reset(){this.enabled=false;this.history.clear()}
 get composing(){return !!this.owner}
 ownsComposition(area:HTMLTextAreaElement){return this.owner===area}
 bind(pane:string,area:HTMLTextAreaElement,source:Source){if(pane!=='script')this.enabled=true;this.bindings.set(area,{pane,area,source,kind:''});this.paint(area,source)}
 paint(area:HTMLTextAreaElement,source:Source){
  const binding=this.bindings.get(area);if(!binding)return
  binding.source=source;this.current()
  this.reconcile()
 }
 detach(area:HTMLTextAreaElement){
  const wasActive=this.host.field.current===area
  if(this.owner===area)this.finishComposition(area,true)
  this.bindings.delete(area)
  if(wasActive){this.host.field.current=null;this.activePane='script'}
  this.reconcile();if(wasActive)this.host.changed()
 }
 // A save receipt can advance just the revision before React paints each
 // pane. Keep the author's active pane if the complete DOM text and mounted
 // target still agree. Otherwise a primary-first paint steals its selection.
 private adoptReceipt(binding:Binding,current:Source){
  const {source,area}=binding
  if(current.revision>source.revision&&sameTarget(source,current)&&source.text===current.text&&
    matchesDOM(area,current)&&area.value===current.text)binding.source=current
 }
 private reconcile(){
  this.current()
  if(this.owner&&!visible(this.owner))this.finishComposition(this.owner,true)
  const current=this.source
  const active=this.host.field.current&&this.bindings.get(this.host.field.current)
  if(current&&active&&active.pane===this.activePane)this.adoptReceipt(active,current)
  const eligible=[...this.bindings.values()].filter(b=>current&&same(b.source,current)&&matchesDOM(b.area,current)&&visible(b.area))
  const next=this.owner?this.bindings.get(this.owner):eligible.find(b=>b.pane===this.activePane)??eligible.find(b=>b.pane==='script')??eligible[0]
  if(next&&(!this.host.blocked()||this.host.field.current===next.area)){
   if(this.activePane!==next.pane){this.activePane=next.pane;this.host.changed()}
   this.host.field.current=next.area
  }
  for(const binding of this.bindings.values())binding.area.readOnly=this.host.blocked()||binding.area!==this.host.field.current||!!current&&!same(binding.source,current)||!!this.owner&&this.owner!==binding.area
 }
 activate(area:HTMLTextAreaElement){
  this.reconcile()
  const current=this.source,binding=this.bindings.get(area)
  if(this.owner&&this.owner!==area){this.owner.focus({preventScroll:true});return false}
  if(binding&&current)this.adoptReceipt(binding,current)
  if(!binding||!current||!same(binding.source,current)||!matchesDOM(area,current)||!visible(area)||this.host.blocked())return false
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
  // Only a matching beforeinput/input pair can describe a replacement.
  // History operations and a later IME update can change other ranges.
  let range = binding.selection
  if (range && range.start === range.end && before.length === text.length + 1 &&
      (kind === 'deleteContentBackward' || kind === 'deleteContentForward')) {
   const start = range.start - (kind === 'deleteContentBackward' ? 1 : 0)
   if (before[start] === '\n') range = {start,end:start + 1}
  }
  const exact = range && range.start < range.end && kind === binding.kind &&
   /^(delete|insert)/.test(kind) && area.selectionStart === area.selectionEnd &&
   area.selectionEnd === range.end + text.length - before.length
  this.host.change(text,exact ? range : undefined,kind)
  const current=this.host.current();if(current){this.source=current;binding.source=current}
  binding.selection=undefined;binding.kind='';return true
 }
 composition(area:HTMLTextAreaElement,active:boolean){
  if(active){
   if(!this.activate(area))return
   this.owner=area;this.compositionStart={text:this.source!.text,selection:selection(area),pane:this.activePane};this.host.composition(true)
  }else{this.finishComposition(area,false)}
  this.reconcile();this.host.changed()
 }
 private finishComposition(area:HTMLTextAreaElement,retire:boolean){
  if(this.owner!==area)return
  const binding=this.bindings.get(area),current=this.host.current(),start=this.compositionStart
  const valid=!!binding&&!!current&&sameTarget(binding.source,current)&&binding.source.text===current.text&&current.revision>=binding.source.revision&&matchesDOM(area,current)
  // composition(false) rereads Writer.field. Clear it before releasing a stale
  // owner, or the retired DOM could overwrite the newly chosen chapter.
  if(valid){
   this.host.field.current=area
   if(area.value!==current.text)this.host.change(area.value)
  }else this.host.field.current=null
  this.host.composition(false)
  const after=this.host.current()
  if(valid&&this.enabled&&start&&after)this.history.record(start.text,after.text,start.pane,'composition',start.selection,selection(area))
  this.owner=undefined;this.compositionStart=undefined;if(valid)this.source=after;else this.history.clear()
  if(retire||!valid){this.host.field.current=null;this.activePane='script';if(retire)this.host.notice(valid?'输入视图已收纳或关闭，最后输入已保留在当前正文。':'旧输入视图已结束，未将旧正文写入当前章节。')}
  this.host.changed()
 }
 key(area:HTMLTextAreaElement,event:{code:string;ctrlKey:boolean;metaKey:boolean;altKey:boolean;shiftKey:boolean;isComposing:boolean}){
  if(!this.owner&&!event.isComposing&&(event.ctrlKey||event.metaKey)&&['KeyS','KeyF','KeyH'].includes(event.code)&&!this.activate(area)){this.host.notice('视图已变化，已停止使用旧选区执行命令。');return true}
  if((this.owner||event.isComposing)&&(event.ctrlKey||event.metaKey)&&['KeyS','KeyF','KeyH'].includes(event.code))return true
  if(this.owner||event.isComposing||!this.enabled||event.altKey||!(event.ctrlKey||event.metaKey)||!['KeyZ','KeyY'].includes(event.code))return false
  if(!event.isComposing&&!this.owner)this.undo(area,event.code==='KeyY'||event.shiftKey)
  return true
 }
 private undo(area:HTMLTextAreaElement,redo:boolean){
  if(!this.activate(area)||this.owner)return
  const result=this.history.step(this.source!.text,redo)
  if(!result){this.host.notice(redo?'本次联动会话没有可重做的修改。':'本次联动会话没有可撤销的修改。');return}
  this.host.change(result.text,undefined,redo?'historyRedo':'historyUndo')
  const current=this.host.current();if(current){this.source=current;this.bindings.get(area)!.source=current}
  this.host.field.current=null;area.readOnly=true
  this.host.restore(area,result.text,result.selection)
 }
}
