import {expect,it,vi} from 'vitest'
import {assign,defaults} from './registry'
import {saveSettings,snapshot,storageKey} from './store'
function memory(){const values=new Map<string,string>();return {getItem:(k:string)=>values.get(k)??null,setItem:(k:string,v:string)=>{values.set(k,v)}}}
it('freezes the reviewed command payload and snapshot before a cross-page lock wait',async()=>{
 const storage=memory(),base=snapshot(storage),draft=assign(defaults(),'project.search','Ctrl Shift 1');let release!:()=>void;const gate=new Promise<void>(r=>{release=r})
 vi.stubGlobal('navigator',{locks:{request:async(_key:string,run:()=>unknown)=>{await gate;return run()}}})
 try{const saving=saveSettings(base,draft,storage);draft.keys['project.search']='Ctrl Shift 9';draft.toolbar.push('visual.assets');base.raw='unreviewed latest bytes';base.revision=99;release();const saved=await saving;expect(saved.revision).toBe(1);expect(saved.settings.keys['project.search']).toBe('Ctrl Shift 1');expect(saved.settings.toolbar).toEqual([]);expect(snapshot(storage)).toEqual(saved)}finally{vi.unstubAllGlobals()}
})
it('does not let a changed base object silently authorize rebasing stale command settings',async()=>{
 const storage=memory(),base=snapshot(storage);let release!:()=>void;const gate=new Promise<void>(r=>{release=r});vi.stubGlobal('navigator',{locks:{request:async(_key:string,run:()=>unknown)=>{await gate;return run()}}})
 try{
  const saving=saveSettings(base,assign(defaults(),'project.search','Ctrl Shift 1'),storage);const rejected=expect(saving).rejects.toThrow(/另一窗口/)
  const external={version:1,revision:1,settings:assign(defaults(),'visual.assets','Ctrl Shift 2')};const raw=JSON.stringify(external);storage.setItem(storageKey,raw);expect(snapshot(storage).problem).toBeUndefined();Object.assign(base,snapshot(storage));release();await rejected;expect(storage.getItem(storageKey)).toBe(raw)
 }finally{vi.unstubAllGlobals()}
})
