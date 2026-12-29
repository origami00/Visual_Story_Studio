import {expect,it} from 'vitest'
import {LinkedSession,type Source} from './session'
import {LinkedHistory,difference,mapOffset} from './history'
const initial:Source={projectId:'project',workId:'work',documentId:'second-document',chapterId:'chapter',view:1,revision:3,text:'甲🌊灯塔尾'}
function fixture(linked=true){
 let current={...initial},blocked=false,compose=false,changed=0
 const field:{current:HTMLTextAreaElement|null}={current:null},messages:string[]=[],writes:string[]=[],restores:unknown[]=[]
 function area(){return {isConnected:true,clientWidth:200,closest:()=>null,dataset:{document:initial.chapterId,view:String(initial.view)},value:initial.text,readOnly:false,selectionStart:0,selectionEnd:0,selectionDirection:'none',focus(){},scrollTop:0} as unknown as HTMLTextAreaElement}
 const primary=area(),second=area()
 const change=(text:string)=>{if(current.text!==text){writes.push(text);current={...current,text}}}
 const session=new LinkedSession({field,current:()=>current,blocked:()=>blocked,change,composition:value=>{compose=value;if(!value&&field.current)change(field.current.value)},notice:text=>messages.push(text),changed:()=>changed++,restore:(area,text,selection)=>restores.push({area,text,selection})})
 session.bind('script',primary,current);if(linked)session.bind('other-pane',second,current)
 const paint=()=>{for(const area of [primary,second]){area.value=current.text;area.dataset.document=current.chapterId;area.dataset.view=String(current.view);session.paint(area,current)}}
 return {session,primary,second,field,messages,writes,restores,paint,get current(){return current},set current(value:Source){current=value},set blocked(value:boolean){blocked=value},get compose(){return compose},get changed(){return changed}}
}
it('binds one Writer field alias while each view retains its own textarea',()=>{
 const f=fixture();expect(f.field.current).toBe(f.primary);expect(f.second.readOnly).toBe(true)
 expect(f.session.focusPane('other-pane')).toBe(true);expect(f.field.current).toBe(f.second);expect(f.primary.readOnly).toBe(true)
 f.session.beforeInput(f.second,'insertText');f.second.value='来自联动视图';f.session.edit(f.second,f.second.value)
 expect(f.writes).toEqual(['来自联动视图']);f.paint();expect(f.primary.value).toBe(f.second.value)
 f.session.detach(f.second);expect(f.field.current).toBe(f.primary);expect(f.current.text).toBe('来自联动视图')
})
it('stops a stale unpainted view before it can overwrite the accepted edit',()=>{
 const f=fixture();f.session.beforeInput(f.primary,'insertText');f.primary.value='当前编辑';f.session.edit(f.primary,f.primary.value)
 expect(f.session.beforeInput(f.second,'insertText')).toBe(false);expect(f.writes).toEqual(['当前编辑']);expect(f.messages).toHaveLength(1)
 f.paint();expect(f.session.beforeInput(f.second,'insertText')).toBe(true)
})
it('rejects old document, chapter and view bindings without guessing by work',()=>{
 for(const mutation of [{documentId:'primary-document'},{chapterId:'other-chapter'},{view:2},{projectId:'other-project'}]){
  const f=fixture();f.current={...f.current,...mutation};expect(f.session.beforeInput(f.second,'insertText')).toBe(false);expect(f.writes).toEqual([])
 }
})
it('pins composition ownership even when another readonly view receives focus',()=>{
 const f=fixture();f.session.enable();f.session.composition(f.second,true)
 expect(f.session.key(f.second,{code:'KeyS',ctrlKey:true,metaKey:false,altKey:false,shiftKey:false,isComposing:true})).toBe(true)
 expect(f.session.beforeInput(f.second,'historyUndo')).toBe(false);expect(f.writes).toEqual([])
 expect(f.compose).toBe(true);expect(f.field.current).toBe(f.second);expect(f.session.activate(f.primary)).toBe(false)
 f.second.value='组词完成';f.session.edit(f.second,f.second.value);f.session.composition(f.second,false)
 expect(f.compose).toBe(false);expect(f.writes.at(-1)).toBe('组词完成');f.paint()
 expect(f.session.key(f.primary,{code:'KeyZ',ctrlKey:true,metaKey:false,altKey:false,shiftKey:false,isComposing:false})).toBe(true)
 expect(f.current.text).toBe(initial.text)
})
it('shares undo/redo across views and leaves no old DOM alias during a queued close',()=>{
 const f=fixture();f.session.enable();f.session.beforeInput(f.primary,'insertText');f.primary.value='甲';f.session.edit(f.primary,'甲');f.paint()
 f.session.beforeInput(f.second,'insertFromPaste');f.second.value='甲乙';f.session.edit(f.second,'甲乙');f.paint()
 const key=(redo=false)=>f.session.key(f.second,{code:redo?'KeyY':'KeyZ',ctrlKey:true,metaKey:false,altKey:false,shiftKey:false,isComposing:false})
 key();expect(f.current.text).toBe('甲');expect(f.field.current).toBe(null);f.paint()
 key();expect(f.current.text).toBe(initial.text);f.paint();key(true);expect(f.current.text).toBe('甲')
})
it('blocks edits and undo during a save barrier and retains native undo until linking is enabled',()=>{
 const f=fixture(false),event={code:'KeyZ',ctrlKey:true,metaKey:false,altKey:false,shiftKey:false,isComposing:false}
 expect(f.session.key(f.primary,event)).toBe(false);f.session.enable();f.blocked=true
 expect(f.session.beforeInput(f.second,'insertText')).toBe(false);expect(f.session.key(f.second,event)).toBe(true);expect(f.writes).toEqual([])
})
it('cannot replay a linked undo into a different document or restored generation',()=>{
 const f=fixture();f.session.enable();f.session.beforeInput(f.primary,'insertText');f.primary.value='编辑';f.session.edit(f.primary,'编辑');f.paint()
 f.current={...f.current,view:2,text:'恢复后的内容'};f.paint();f.session.beforeInput(f.primary,'historyUndo')
 expect(f.current.text).toBe('恢复后的内容');expect(f.writes).toEqual(['编辑'])
})
it('records scalar-safe differences and maps only the changed span of an independent selection',()=>{
 const patch=difference('甲🌊灯塔尾','甲🌙灯塔尾');expect(patch).toEqual({start:1,removed:'🌊',inserted:'🌙'})
 expect(mapOffset(4,patch)).toBe(4);expect(mapOffset(0,patch)).toBe(0)
 const inserted=difference('甲灯塔','甲远方灯塔');expect(mapOffset(3,inserted)).toBe(5)
})
it('bounds retained undo deltas and rejects a changed base rather than applying old offsets',()=>{
 const h=new LinkedHistory(8,2),sel={start:0,end:0}
 h.record('','甲乙','one','insertFromPaste',sel,sel);h.record('甲乙','甲乙丙丁','two','insertFromPaste',sel,sel);h.record('甲乙丙丁','甲乙丙丁戊己','one','insertFromPaste',sel,sel)
 expect(h.step('甲乙丙丁戊己')?.text).toBe('甲乙丙丁');expect(h.step('甲乙丙丁')?.text).toBe('甲乙');expect(h.step('甲乙')).toBeUndefined()
 h.record('甲','乙','one','insertFromPaste',sel,sel);expect(h.step('外部变化')).toBeUndefined()
})

it('keeps a final composition input arriving after compositionend in the same undo step',()=>{
 const history=new LinkedHistory(),selection={start:3,end:3}
 history.record('old','old灯','one','composition',selection,{start:4,end:4},1)
 history.record('old灯','old灯塔','one','insertFromComposition',{start:4,end:4},{start:5,end:5},2)
 expect(history.step('old灯塔')?.text).toBe('old')
 expect(history.step('old')).toBeUndefined()
})

it('adopts a save acknowledgement only for the identical full body and exact mounted target',()=>{
 const f=fixture();f.current={...f.current,revision:4};expect(f.session.focusPane('other-pane')).toBe(true)
 expect(f.field.current).toBe(f.second);expect(f.session.key(f.second,{code:'KeyF',ctrlKey:true,metaKey:false,altKey:false,shiftKey:false,isComposing:false})).toBe(false)
 const changed=fixture();changed.current={...changed.current,revision:4,text:'较新的正文'};expect(changed.session.focusPane('other-pane')).toBe(false)
})
it('keeps the linked selection active when the primary pane paints a save receipt first',()=>{
 const f=fixture();expect(f.session.focusPane('other-pane')).toBe(true)
 f.current={...f.current,revision:4}
 f.session.paint(f.primary,f.current)
 expect(f.field.current).toBe(f.second);expect(f.second.readOnly).toBe(false)
 f.session.paint(f.second,f.current)
 expect(f.session.activePane).toBe('other-pane');expect(f.primary.readOnly).toBe(true)
})
it('never borrows a linked view with stale text or an obsolete DOM generation on a receipt',()=>{
 for(const stale of ['text','view']){
  const f=fixture();f.session.focusPane('other-pane')
  f.current={...f.current,revision:4}
  if(stale==='text')f.second.value='未同步的旧稿'
  else f.second.dataset.view='9'
  f.session.paint(f.primary,f.current)
  expect(f.field.current).toBe(f.primary);expect(f.second.readOnly).toBe(true)
 }
})
it('retires a detached owner with the final DOM input even when no input event arrived',()=>{
 const f=fixture();f.session.enable();f.session.composition(f.second,true);f.second.value='未派发 input 的最后组词🌊';f.session.detach(f.second)
 expect(f.current.text).toBe('未派发 input 的最后组词🌊');expect(f.compose).toBe(false);expect(f.session.composing).toBe(false)
 f.paint();expect(f.field.current).toBe(f.primary);expect(f.session.beforeInput(f.primary,'historyUndo')).toBe(false);expect(f.current.text).toBe(initial.text)
})
it('releases a hidden owner and keeps its final input in the one Writer draft',()=>{
 const f=fixture();f.session.composition(f.second,true);f.second.value='收纳时的最后输入';Object.defineProperty(f.second,'clientWidth',{value:0})
 f.session.paint(f.primary,f.current);expect(f.compose).toBe(false);expect(f.session.composing).toBe(false);expect(f.current.text).toBe('收纳时的最后输入')
 f.paint();expect(f.field.current).toBe(f.primary);expect(f.session.beforeInput(f.primary,'insertText')).toBe(true)
})
it('never lets composition(false) reread an old DOM into a newly chosen chapter or generation',()=>{
 for(const mutation of [{chapterId:'new-chapter',view:2},{documentId:'new-document',view:2},{view:2}]){
  const f=fixture();f.session.composition(f.second,true);f.second.value='旧 DOM 尾字';f.current={...f.current,...mutation,text:'新会话正文'}
  f.session.detach(f.second);expect(f.current.text).toBe('新会话正文');expect(f.writes).toEqual([]);expect(f.compose).toBe(false);expect(f.session.composing).toBe(false)
 }
})
it('ignores a retired DOM compositionend while a different current owner is composing',()=>{
 const f=fixture();f.session.composition(f.second,true);f.session.detach(f.second);f.current={...f.current,chapterId:'next',view:2,text:'下一章'};f.paint()
 f.session.composition(f.primary,true);f.session.composition(f.second,false);expect(f.compose).toBe(true);expect(f.session.ownsComposition(f.primary)).toBe(true)
 f.session.composition(f.primary,false);expect(f.compose).toBe(false);expect(f.current.text).toBe('下一章')
})
it('retains a tail across an in-flight save acknowledgement and releases the composition owner',()=>{
 const f=fixture();f.session.composition(f.second,true);f.current={...f.current,revision:4};f.second.value='确认回执期间的尾字';f.session.detach(f.second)
 expect(f.current.text).toBe('确认回执期间的尾字');expect(f.compose).toBe(false)
})

it('rejects an old DOM even if React has already supplied a newer binding snapshot',()=>{
 const f=fixture();f.session.composition(f.second,true);f.second.value='旧输入';f.current={...f.current,chapterId:'new',view:2,text:'新的正文'}
 f.session.paint(f.second,f.current);expect(f.compose).toBe(false);expect(f.current.text).toBe('新的正文');expect(f.writes).toEqual([])
})

it('clears the retired owner history before another chapter can reuse coincidentally matching text',()=>{
 const f=fixture();f.session.beforeInput(f.primary,'insertText');f.primary.value='相同文字';f.session.edit(f.primary,f.primary.value);f.paint();f.session.composition(f.second,true)
 f.current={...f.current,chapterId:'different',view:2,text:'相同文字'};f.session.detach(f.second);f.paint()
 f.session.key(f.primary,{code:'KeyZ',ctrlKey:true,metaKey:false,altKey:false,shiftKey:false,isComposing:false})
 expect(f.current.text).toBe('相同文字');expect(f.writes).toEqual(['相同文字'])
})
