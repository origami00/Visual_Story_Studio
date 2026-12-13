import {expect,it,vi} from 'vitest'
import {LayoutStore,presets} from './layoutTemplates'
import {backupIndexKey,beginIntent,intentKey,layoutKey,legacyLayoutKey,source,type Preferences} from './layoutRecoveryProtocol'
import {uniqueConfigJson} from './layoutConfigJson'
function memory(){const values=new Map<string,string>();return {values,getItem:(k:string)=>values.get(k)??null,setItem:(k:string,v:string)=>{values.set(k,v)},removeItem:(k:string)=>{values.delete(k)}}}
function original(){return ' \r\n'+JSON.stringify({layout_schema_version:2,revision:17,layouts:{active:presets[1].layout,previous:null,templates:[]}},null,2)+'\r\n'}
function corrupt(){return JSON.stringify({layout_schema_version:2,revision:17,layouts:{active:{id:'script',kind:'unsupported'},previous:null,templates:[]}})}
function entries(s:Preferences){return JSON.parse(s.getItem(backupIndexKey)!).entries as {id:string;complete:boolean;keys:string[]}[]}
function saved(s:Preferences,id:string,key:string){return s.getItem('vss.writer.areas.preserved.'+id+'.'+key)}
it('recognizes an interrupted window operation without assuming native windows finished',async()=>{
 const s=memory(),raw=original();s.setItem(layoutKey,raw);s.setItem(legacyLayoutKey,' \n{"id":"script","kind":"script"} ')
 const store=new LayoutStore(()=>s);let finish!:()=>void
 const pending=store.write({...store.initial,active:presets[2].layout},()=>new Promise<void>(r=>{finish=r}))
 await Promise.resolve();const attempted=s.getItem(layoutKey),intent=s.getItem(intentKey)!
 expect(JSON.parse(intent).before).toBe(raw)
 const reopened=new LayoutStore(()=>s);expect(reopened.warning).toMatch(/中断|未确认/);expect(reopened.recovery?.choices).toEqual(['keep','previous'])
 await expect(reopened.recover('previous',false)).rejects.toThrow(/确认/);expect(s.getItem(backupIndexKey)).toBeNull()
 const receipt=await reopened.recover('previous',true)
 expect(s.getItem(layoutKey)).toBe(raw);expect(s.getItem(intentKey)).toBeNull();expect(saved(s,receipt.backup,'primary')).toBe(attempted);expect(saved(s,receipt.backup,'intent')).toBe(intent);expect(JSON.parse(saved(s,receipt.backup,'intent')!).before).toBe(raw);expect(entries(s)[0].complete).toBe(true)
 finish();await expect(pending).rejects.toThrow(/恢复意图/);expect(s.getItem(layoutKey)).toBe(raw);expect(new LayoutStore(()=>s).warning).toBeUndefined()
})
it('keeps a concurrent third configuration and refuses an old recovery confirmation',async()=>{
 const s=memory();s.setItem(layoutKey,original());const store=new LayoutStore(()=>s)
 const attempt=JSON.stringify({layout_schema_version:2,revision:18,layouts:{...store.initial,active:presets[2].layout}});beginIntent(s,attempt);s.setItem(layoutKey,attempt)
 const stale=new LayoutStore(()=>s)
 const external=JSON.stringify({layout_schema_version:2,revision:19,layouts:store.initial});s.setItem(layoutKey,external)
 await expect(stale.recover('previous',true)).rejects.toThrow(/其他窗口/);expect(s.getItem(backupIndexKey)).toBeNull()
 const current=new LayoutStore(()=>s);expect(current.recovery?.choices).toEqual(['keep']);await expect(current.recover('previous',true)).rejects.toThrow(/不可用/)
 await current.recover('keep',true);expect(s.getItem(layoutKey)).toBe(external);expect(s.getItem(intentKey)).toBeNull()
})
it('preserves supported corrupt bytes before explicitly creating a new safe configuration',async()=>{
 const s=memory(),raw=corrupt();s.setItem(layoutKey,raw);const store=new LayoutStore(()=>s)
 expect(store.recovery?.choices).toEqual(['safe']);const preview=store.recoveryPreview('safe')!;Object.assign(preview.active,{text:'must never be stored'})
 const receipt=await store.recover('safe',true);expect(saved(s,receipt.backup,'primary')).toBe(raw)
 const current=JSON.parse(s.getItem(layoutKey)!);expect(current.revision).toBe(18);expect(current.layouts.templates).toEqual([]);expect(s.getItem(layoutKey)).not.toContain('must never');expect(new LayoutStore(()=>s).warning).toBeUndefined()
})
it('never overwrites future, malformed, duplicate-version or future-intent data',async()=>{
 for(const raw of [JSON.stringify({layout_schema_version:99,revision:1,layouts:{}}),'{','{"layout_schema_version":99,"layout_schema_version":2,"revision":1,"layouts":{}}']){
  const s=memory();s.setItem(layoutKey,raw);const store=new LayoutStore(()=>s);expect(store.recovery?.choices).toEqual([]);await expect(store.write(store.initial)).rejects.toThrow();await expect(store.recover('safe',true)).rejects.toThrow(/不可用/);const receipt=await store.recover('preserve',true);expect(saved(s,receipt.backup,'primary')).toBe(raw);expect(s.getItem(layoutKey)).toBe(raw)
 }
 const s=memory();s.setItem(layoutKey,original());const future='{"schema":"vss.device-layout-intent.v99"}';s.setItem(intentKey,future);const store=new LayoutStore(()=>s);expect(store.recovery?.choices).toEqual([]);await store.recover('preserve',true);expect(s.getItem(intentKey)).toBe(future);expect(s.getItem(layoutKey)).toBe(original())
})
it('fails closed on quota, failed readback and interruption before the primary write',async()=>{
 for(const mode of ['quota','readback'] as const){const s=memory(),raw=corrupt();s.setItem(layoutKey,raw);const storage={...s,setItem(k:string,v:string){if(k.includes('.preserved.')&&k.endsWith('.primary')){if(mode==='quota')throw Error('quota');s.setItem(k,v+'!')}else s.setItem(k,v)}};const store=new LayoutStore(()=>storage);await expect(store.recover('safe',true)).rejects.toThrow();expect(s.getItem(layoutKey)).toBe(raw);expect(entries(s)[0].complete).toBe(false)}
 const s=memory();s.setItem(layoutKey,original());let fail=true;const storage={...s,setItem(k:string,v:string){if(k===layoutKey&&fail)throw Error('write interrupted');s.setItem(k,v)}};const store=new LayoutStore(()=>storage);await expect(store.write({...store.initial,active:presets[2].layout},async()=>{})).rejects.toThrow('write interrupted');expect(s.getItem(layoutKey)).toBe(original());expect(s.getItem(intentKey)).not.toBeNull();fail=false;const reopened=new LayoutStore(()=>storage);expect(reopened.recovery?.choices).toEqual(['keep']);await reopened.recover('keep',true);expect(s.getItem(intentKey)).toBeNull()
})
it('retains at most four indexed preservation attempts and refuses unknown preservation versions',async()=>{
 const s=memory();for(let i=0;i<4;i++){s.setItem(layoutKey,corrupt().replace('17',''+(17+i)));await new LayoutStore(()=>s).recover('preserve',true)}
 const reused=await new LayoutStore(()=>s).recover('preserve',true);expect(reused.backup).toBe(entries(s)[3].id);expect(entries(s)).toHaveLength(4)
 s.setItem(layoutKey,corrupt().replace('17','99'));const before=new Map(s.values);await expect(new LayoutStore(()=>s).recover('safe',true)).rejects.toThrow(/4 份/);expect(s.values).toEqual(before)
 const other=memory();other.setItem(layoutKey,corrupt());other.setItem(backupIndexKey,'{"schema":"future"}');await expect(new LayoutStore(()=>other).recover('safe',true)).rejects.toThrow();expect(other.getItem(backupIndexKey)).toBe('{"schema":"future"}');expect(other.getItem(layoutKey)).toBe(corrupt())
})
it('keeps exact rollback on window failure and leaves a pending intent when final acknowledgement fails',async()=>{
 const s=memory();s.setItem(layoutKey,original());const store=new LayoutStore(()=>s);await expect(store.write({...store.initial,active:presets[2].layout},async()=>{throw Error('window failed')})).rejects.toThrow('window failed');expect(source(s)).toEqual({primary:original(),legacy:null,intent:null})
 let fail=true;const storage={...s,removeItem(k:string){if(k===intentKey&&fail)throw Error('ack interrupted');s.removeItem(k)}};const next=new LayoutStore(()=>storage);await expect(next.write({...next.initial,active:presets[2].layout},async()=>{})).rejects.toThrow('ack interrupted');expect(s.getItem(layoutKey)).not.toBe(original());expect(s.getItem(intentKey)).not.toBeNull();fail=false;await new LayoutStore(()=>storage).recover('keep',true);expect(s.getItem(intentKey)).toBeNull()
})
it('rejects escaped duplicate fields and oversized/deep configuration scans',()=>{
 expect(()=>uniqueConfigJson('{"revision":1,"revi\\u0073ion":2}',100)).toThrow(/重复/)
 expect(()=>uniqueConfigJson('['.repeat(70)+'0'+']'.repeat(70),1000)).toThrow(/结构/)
 expect(()=>uniqueConfigJson(' '.repeat(101),100)).toThrow(/限制/)
 expect(uniqueConfigJson('{"x":[true,false,null,-12.5e2,"\\\"{}"]}',1000)).toEqual({x:[true,false,null,-1250,'"{}']})
})
