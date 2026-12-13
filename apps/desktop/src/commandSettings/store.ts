import {defaults,ids,isCommand,assign,limits,type Settings} from './registry'

// Device UI settings only. No user/project IDs or free-form command strings.
export const storageKey='vss.writer.command-settings.v1'
const damaged='本机命令配置损坏或版本较新。已保留原配置，本次仅使用内置命令。'
export const conflict='另一窗口已更改命令配置。当前草稿保留，请重新读取后再编辑。'
export type Snapshot={raw:string|null;revision:number;settings:Settings;problem?:string}
type Store=Pick<Storage,'getItem'|'setItem'>
const intact=(s:unknown):s is Record<string,unknown>=>!!s&&typeof s==='object'&&!Array.isArray(s)
const check=(value:unknown):Settings=>{
  if(!intact(value)||Object.keys(value).length!==3||!intact(value.keys))throw new Error(damaged)
  let settings=defaults()
  for(const [id,key] of Object.entries(value.keys)){
    if(!isCommand(id)||typeof key!=='string'||!key)throw new Error(damaged)
    settings=assign(settings,id,key)
  }
  for(const name of ['toolbar','menu'] as const){
    const items=value[name]
    if(!Array.isArray(items)||items.length>limits[name]||!items.every(isCommand)||
        new Set(items).size!==items.length)throw new Error(damaged)
    settings[name]=[...items]
  }
  return settings
}
function encode(revision:number,s:Settings){
  if(!Number.isSafeInteger(revision)||revision<1)throw new Error(damaged)
  const settings=check(s)
  const keys=Object.fromEntries(ids.filter(id=>settings.keys[id]).map(id=>[id,settings.keys[id]]))
  return JSON.stringify({version:1,revision,settings:{...settings,keys}})
}
export const equal=(a:Settings,b:Settings)=>encode(1,a)===encode(1,b)

export function snapshot(store?:Store):Snapshot{
  let raw:string|null=null
  try{
    raw=(store??localStorage).getItem(storageKey)
    if(raw===null)return {raw,revision:0,settings:defaults()}
    if(raw.length>8192)throw new Error(damaged)
    const {version,revision,settings}=JSON.parse(raw)
    // Only accept the precise v1 bytes we generate. Duplicate/extra keys,
    // including escaped aliases for a previous key, are not rewritten.
    if(version!==1||encode(revision,settings)!==raw)throw new Error(damaged)
    return {raw,revision,settings}
  }catch{return {raw,revision:0,settings:defaults(),problem:damaged}}
}

export async function saveSettings(base:Snapshot,settings:Settings,store?:Store):Promise<Snapshot>{
  if(base.problem)throw new Error(damaged)
  // Capture the reviewed baseline and payload before waiting for another page.
  const expected={raw:base.raw,revision:base.revision}
  const candidate=check(settings)
  const commit=()=>{
    const latest=snapshot(store)
    if(latest.problem||latest.raw!==expected.raw||latest.revision!==expected.revision)throw new Error(conflict)
    if(equal(candidate,latest.settings))return latest
    const raw=encode(expected.revision+1,candidate)
    if(raw.length>8192)throw new Error(damaged)
    try{(store??localStorage).setItem(storageKey,raw)}
    catch{throw new Error('本机配置不可写。已保留草稿，请检查可用空间和写入权限。')}
    const saved=snapshot(store)
    if(saved.problem||saved.raw!==raw)throw new Error(conflict)
    return saved
  }
  if(globalThis.navigator?.locks)return navigator.locks.request(storageKey,commit)
  // The host's single owner window is the only editor on older WebViews.
  return commit()
}
