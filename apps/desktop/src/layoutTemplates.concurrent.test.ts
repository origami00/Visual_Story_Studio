import {expect,it,vi} from 'vitest'
import {LayoutStore,presets} from './layoutTemplates'
import {intentKey,layoutKey} from './layoutRecoveryProtocol'
function memory(){const values=new Map<string,string>();return {getItem:(k:string)=>values.get(k)??null,setItem:(k:string,v:string)=>{values.set(k,v)},removeItem:(k:string)=>{values.delete(k)}}}
it('keeps each queued call on its own baseline instead of inheriting an earlier call success',async()=>{
 const storage=memory(),store=new LayoutStore(()=>storage);let release!:()=>void;const gate=new Promise<void>(r=>{release=r});let tail=Promise.resolve<unknown>(undefined)
 vi.stubGlobal('navigator',{locks:{request:async(_key:string,run:()=>Promise<void>)=>{await gate;const result=tail.then(run);tail=result.catch(()=>{});return result}}})
 try{
  const first=store.write({...store.initial,templates:[{name:'先保存的模板',layout:presets[1].layout}]})
  const restore=vi.fn(async()=>{})
  const second=store.write({...store.initial,templates:[{name:'旧快照模板',layout:presets[2].layout}]},restore)
  const rejected=expect(second).rejects.toThrow(/其他窗口/);release();await first;const raw=storage.getItem(layoutKey);await rejected
  expect(storage.getItem(layoutKey)).toBe(raw);expect(JSON.parse(raw!).layouts.templates.map((t:{name:string})=>t.name)).toEqual(['先保存的模板']);expect(JSON.parse(raw!).revision).toBe(1);expect(restore).not.toHaveBeenCalled();expect(storage.getItem(intentKey)).toBeNull()
  const fresh=new LayoutStore(()=>storage);await fresh.write({...fresh.initial,templates:[...fresh.initial.templates,{name:'重新核验后追加',layout:presets[2].layout}]});expect(new LayoutStore(()=>storage).initial.templates).toHaveLength(2)
 }finally{vi.unstubAllGlobals()}
})
