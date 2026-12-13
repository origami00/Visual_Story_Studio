import {uniqueConfigJson} from './layoutConfigJson'
// Private Device preferences only. Never a content checkpoint or project DB.
export interface Preferences {getItem(key:string):string|null;setItem(key:string,value:string):void;removeItem(key:string):void}
export const layoutKey='vss.writer.areas.v2',legacyLayoutKey='vss.writer.areas.v1'
export const intentKey='vss.writer.areas.pending.v1'
const backupPrefix='vss.writer.areas.preserved.'
export const backupIndexKey=backupPrefix+'index.v1'
const maxRaw=1_200_000,maxBackups=4
export interface Source{primary:string|null;legacy:string|null;intent:string|null}
export interface Intent{schema:'vss.device-layout-intent.v1';token:string;before:string|null;legacy:string|null;attempted:string}
export const source=(s:Preferences):Source=>({primary:s.getItem(layoutKey),legacy:s.getItem(legacyLayoutKey),intent:s.getItem(intentKey)})
export function sameSource(s:Preferences,expected:Source){const now=source(s);return now.primary===expected.primary&&now.legacy===expected.legacy&&now.intent===expected.intent}
export function readIntent(raw:string|null):Intent|undefined{
 if(raw===null)return
 if(raw.length>maxRaw)throw Error('布局恢复意图超出限制，原值已保留。')
 let v:Intent
 try{v=uniqueConfigJson(raw,maxRaw) as Intent}catch{throw Error('布局恢复意图无法辨识，原值已保留。')}
 if(!v||Object.keys(v).sort().join()!=='attempted,before,legacy,schema,token'||v.schema!=='vss.device-layout-intent.v1'||typeof v.token!=='string'||!/^[0-9a-f-]{36}$/.test(v.token)||!['before','legacy'].every(k=>v[k as 'before'|'legacy']===null||typeof v[k as 'before'|'legacy']==='string')||typeof v.attempted!=='string')throw Error('布局恢复意图版本或结构不受支持，原值已保留。')
 return v
}
export function beginIntent(s:Preferences,attempted:string){
 const before=source(s)
 if(before.intent!==null)throw Error('上次辅助窗口恢复尚未确认，请先打开布局恢复与诊断。')
 const raw=JSON.stringify({schema:'vss.device-layout-intent.v1',token:crypto.randomUUID(),before:before.primary,legacy:before.legacy,attempted} satisfies Intent)
 if(raw.length>maxRaw)throw Error('布局恢复意图超出本机保全限制；原配置未改动。')
 s.setItem(intentKey,raw)
 if(s.getItem(intentKey)!==raw)throw Error('无法核对布局恢复意图；原配置未改动。')
 return raw
}
export function clearIntent(s:Preferences,raw:string,expectedPrimary:string|null,expectedLegacy=readIntent(raw)!.legacy){
 if(s.getItem(intentKey)!==raw||s.getItem(layoutKey)!==expectedPrimary||(expectedPrimary===null&&s.getItem(legacyLayoutKey)!==expectedLegacy))throw Error('布局配置或恢复意图已变化，请打开布局恢复与诊断。')
 s.removeItem(intentKey)
 if(s.getItem(intentKey)!==null)throw Error('恢复意图尚未清理，请打开布局恢复与诊断。')
}
interface Entry{id:string;at:number;reason:string;keys:('primary'|'legacy'|'intent')[];complete:boolean}
function index(s:Preferences):Entry[]{
 const raw=s.getItem(backupIndexKey)
 if(raw===null)return []
 if(raw.length>16384)throw Error('本机保全目录无法辨识；原配置未改动。')
 let v:{schema:string;entries:Entry[]}
 try{v=uniqueConfigJson(raw,16384) as typeof v}catch{throw Error('本机保全目录无法辨识；原配置未改动。')}
 if(!v||Object.keys(v).sort().join()!=='entries,schema'||v.schema!=='vss.device-layout-preservation.v1'||!Array.isArray(v.entries)||v.entries.length>maxBackups||v.entries.some(e=>!e||Object.keys(e).sort().join()!=='at,complete,id,keys,reason'||typeof e.id!=='string'||!/^[0-9a-f-]{36}$/.test(e.id)||!Number.isSafeInteger(e.at)||e.at<0||typeof e.complete!=='boolean'||typeof e.reason!=='string'||e.reason.length>160||!Array.isArray(e.keys)||e.keys.some(k=>!['primary','legacy','intent'].includes(k))))throw Error('本机保全目录版本或结构不受支持；原配置未改动。')
 return v.entries
}
export function preserve(s:Preferences,expected:Source,reason:string){
 if(!sameSource(s,expected))throw Error('其他窗口已改变配置，请重新打开恢复面板核验。')
 const entries=index(s),keys=(['primary','legacy','intent'] as const).filter(k=>expected[k]!==null)
 const reusable=entries.find(entry=>entry.complete&&[...entry.keys].sort().join() === [...keys].sort().join()&&keys.every(key=>s.getItem(backupPrefix+entry.id+'.'+key)===expected[key]))
 if(reusable){if(!sameSource(s,expected))throw Error('配置已变化，请重新核验；保全记录保留。');return reusable.id}
 if(entries.length>=maxBackups)throw Error('本机已有 4 份保全记录；未删除旧副本，原配置保持只读。')
 if(Object.values(expected).some(raw=>raw!==null&&raw.length>maxRaw))throw Error('原配置过大，无法安全新增保全副本；原值未改动。')
 const id=crypto.randomUUID()
 const entry={id,at:Date.now(),reason,keys,complete:false}
 const reservation=JSON.stringify({schema:'vss.device-layout-preservation.v1',entries:[...entries,entry]})
 s.setItem(backupIndexKey,reservation)
 if(s.getItem(backupIndexKey)!==reservation)throw Error('无法预留保全记录；原配置未改动。')
 for(const key of keys){const destination=backupPrefix+id+'.'+key;if(s.getItem(destination)!==null)throw Error('保全位置冲突；原配置未改动。');s.setItem(destination,expected[key]!);if(s.getItem(destination)!==expected[key])throw Error('保全副本读回不一致；原配置未改动。')}
 if(s.getItem(backupIndexKey)!==reservation||!sameSource(s,expected))throw Error('保全过程中配置已变化；原值与已写副本保留。')
 const raw=JSON.stringify({schema:'vss.device-layout-preservation.v1',entries:[...entries,{...entry,complete:true}]})
 s.setItem(backupIndexKey,raw)
 if(s.getItem(backupIndexKey)!==raw||!sameSource(s,expected))throw Error('无法完成保全核验；原配置未改动。')
 return id
}
export const lockDevice=<T>(run:()=>Promise<T>)=>globalThis.navigator?.locks?navigator.locks.request(layoutKey,run):run()
