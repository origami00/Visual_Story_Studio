import {describe,expect,it,vi} from 'vitest'
import {actionsFor,applies,assign,available,bindingFor,chord,defaults,isCommand,listChange,withBindings} from './registry'
import {conflict,equal,saveSettings,snapshot,storageKey} from './store'
import type {Action} from '../UI'
const input=(patch:Partial<KeyboardEvent>={})=>({
  key:'!',code:'Digit1',metaKey:false,altKey:false,shiftKey:true,ctrlKey:true,isComposing:false,
  getModifierState:()=>false,keyCode:49,defaultPrevented:false,repeat:false,...patch,
}) as KeyboardEvent

describe('写作台命令注册',()=>{
  it('只匹配已列入配置的完整组合键，文本编辑、保存、关闭、输入法及按键重复保持原样',()=>{
    expect(chord(input())).toBe('Ctrl Shift 1')
    expect(chord(input({code:'F8'}))).toBe('Ctrl Shift F8')
    for(const code of ['KeyS','KeyN','KeyZ','KeyR','KeyP','KeyW','KeyF','KeyV','KeyX','KeyC','F5','Space','Digit1x','Enter','Numpad1','DigitShift']){
      expect(chord(input({code}))).toBeUndefined()
    }
    for(const patch of [{key:'Dead'},{key:'Process'},{keyCode:229},{ctrlKey:false},{metaKey:true},{altKey:true},
      {isComposing:true},{getModifierState:()=>true},{shiftKey:false}]){
      expect(chord(input(patch))).toBeUndefined()
    }
    expect(chord(input({altKey:true,shiftKey:false}))).toBe('Ctrl Alt 1')
    for(const combination of available){
      expect(assign(defaults(),'app.help',combination).keys['app.help']).toBe(combination)
    }
  })
  it('只从当前可执行命令选择，并阻止同一标识重复登记',()=>{
    const settings=assign(defaults(),'project.search','Ctrl Shift 1')
    const action:Action={label:'检索',icon:'search',command:'project.search',key:'默认',execute:vi.fn()}
    expect(withBindings([action],settings)[0].key).toBe('默认 / Ctrl Shift 1')
    expect(action.key).toBe('默认')
    const active=actionsFor([action],'正文')
    expect(bindingFor(input(),settings,active)).toBe(action)
    for(const e of [input({defaultPrevented:true}),input({repeat:true}),input({isComposing:true})]){
      expect(bindingFor(e,settings,active)).toBeUndefined()
    }
    expect(bindingFor(input(),settings,actionsFor([action],'项目库'))).toBeUndefined()
    expect(bindingFor(input(),settings,actionsFor([{...action,disabled:true}],'正文'))).toBeUndefined()
    expect(()=>actionsFor([action,action],'正文')).toThrow('重复')
    expect(applies('app.appearance','项目库')).toBe(true)
    expect(applies('library.center','项目')).toBe(false)
    expect(applies('project.works','项目')).toBe(true)
    expect(applies('writing.annotation','总览')).toBe(false)
    expect(applies('project.search','总览')).toBe(true)
    expect(isCommand('invoke')).toBe(false)
    expect(isCommand('__proto__')).toBe(false)
    expect(action.execute).not.toHaveBeenCalled()
  })
  it('修改快捷键时冲突不抢占，取消只清除所选项',()=>{
    const settings=assign(defaults(),'visual.assets','Ctrl Shift 2')
    expect(()=>assign(settings,'story.arcs','Ctrl Shift 2')).toThrow('视觉资产')
    expect(()=>assign(settings,'story.arcs','Ctrl S')).toThrow()
    expect(equal(settings,assign(settings,'visual.assets','Ctrl Shift 2'))).toBe(true)
    const clean=assign(settings,'visual.assets','')
    expect(equal(clean,defaults())).toBe(true)
    expect(settings.keys['visual.assets']).toBe('Ctrl Shift 2')
  })
  it('列表排序互相独立，容量有限，无重复 ID',()=>{
    let settings=defaults()
    for(const id of ['app.commands','app.help','visual.assets','visual.boards','story.arcs'] as const){
      settings=listChange(settings,'toolbar',id)
    }
    expect(()=>listChange(settings,'toolbar','story.curves')).toThrow('5')
    const next=listChange(settings,'toolbar','visual.assets',-1)
    expect(next.toolbar[1]).toBe('visual.assets')
    expect(next.menu).toEqual(defaults().menu)
    expect(listChange(next,'toolbar','app.commands',-1)).toBe(next)
    expect(listChange(next,'toolbar','story.arcs').toolbar).not.toContain('story.arcs')
  })
})

function fixture(){
  const items=new Map<string,string>()
  const storage={getItem:(k:string)=>items.get(k)??null,setItem:vi.fn((k:string,v:string)=>{items.set(k,v)})}
  const read=()=>snapshot(storage)
  return {items,storage,read}
}
describe('本机命令配置',()=>{
  it('精确比较快照，重读新版本，不静默覆盖另一窗口',async()=>{
    const {storage,read}=fixture()
    const first=read()
    const next=await saveSettings(first,assign(defaults(),'story.arcs','Ctrl Shift 1'),storage)
    expect(next.revision).toBe(1)
    expect(read()).toEqual(next)
    await expect(saveSettings(first,defaults(),storage)).rejects.toThrow(conflict)
    await expect(saveSettings(next,next.settings,storage)).resolves.toEqual(next)
    expect(storage.setItem).toHaveBeenCalledTimes(1)
  })
  it('损坏、未知版本、多余字段、非注册命令、重复键和伪造权限拒绝重写',async()=>{
    const {items,storage,read}=fixture()
    const next=await saveSettings(read(),assign(defaults(),'app.help','Ctrl Shift 1'),storage)
    const raw=next.raw!
    for(const bad of ['','{}','[]','x'.repeat(9000),
      raw.replace('"version":1','"version":2'),raw.replace('"revision":1','"revision":0'),
      raw.replace('"version":1','"version":1,"version":1'),raw.replace('"version":1','"path":"f","version":1'),
      raw.replace('"app.help":"','"app.privileges":"'),raw.replace('Ctrl Shift 1','Ctrl W'),
      raw.replace('"toolbar":[]','"toolbar":["app.help","app.help"]')]){
      items.set(storageKey,bad)
      expect(read().problem).toBeTruthy()
      await expect(saveSettings(read(),defaults(),storage)).rejects.toThrow()
      expect(items.get(storageKey)).toBe(bad)
    }
  })
  it('写入失败和读回异常不报告成功',async()=>{
    const {storage,read}=fixture()
    const changes=assign(defaults(),'app.help','Ctrl Shift 2')
    storage.setItem.mockImplementationOnce(()=>{throw new Error('quota')})
    await expect(saveSettings(read(),changes,storage)).rejects.toThrow('不可写')
    storage.setItem.mockImplementationOnce(()=>{})
    await expect(saveSettings(read(),changes,storage)).rejects.toThrow(conflict)
    expect(read().raw).toBeNull()
  })
})
