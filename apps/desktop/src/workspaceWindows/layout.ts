import { uniqueConfigJson } from '../layoutConfigJson'
import type { Placement, Spec, Target } from './api'

type StoragePort = Pick<Storage,'getItem'|'setItem'>
const id = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u
const key = (project:string) => 'vss.writer.workspaces.v1.' + project
const unavailable = '辅助窗口布局不可读，原配置已保留。'

function isId(value:unknown): value is string {
  return typeof value === 'string' && value.length === 36 && id.test(value)
}

function isInteger(value:unknown,min:number,max:number):boolean {
  return typeof value==='number' && Number.isInteger(value) && value>=min && value<=max
}

function isPlacement(value:unknown):value is Placement {
  if (!value || typeof value!=='object') return false
  const {preferOther,x,y,width,height}=value as Placement
  return Object.keys(value).length===5 && typeof preferOther==='boolean' &&
    isInteger(x,0,10000) && isInteger(y,0,10000) && isInteger(width,420,3840) && isInteger(height,320,2160)
}

function hasSlotShape(spec:unknown, ids:number): spec is Spec {
  if (!spec || typeof spec !== 'object') return false
  const {role,target,placement} = spec as Spec
  return (placement===undefined ? Object.keys(spec).length===2 : Object.keys(spec).length===3 && isPlacement(placement)) &&
    (role==='reference' || role==='navigator') &&
    !!target && typeof target==='object' && Object.keys(target).length===ids && isId(target.workId) && isId(target.chapterId) &&
    (ids===3 ? isId(target.documentId) : target.documentId===undefined)
}

export function validWindowSlots(value:unknown):value is Spec[] {
  return Array.isArray(value) && value.length<=3 && value.every(slot=>hasSlotShape(slot,3))
}

export type WindowSnapshot = {
  readonly project:string
  readonly raw:string|null
  readonly revision:number
  readonly slots:Spec[]
}

const conflict='另一窗口已修改辅助窗口布局。请刷新后核对再试。'

export function windowSnapshot(project:string, storage:StoragePort = localStorage, known:readonly Target[]=[]): WindowSnapshot {
  if (!isId(project)) throw new Error(unavailable)
  try {
    const raw=storage.getItem(key(project))
    if (raw===null) return {project,raw,revision:0,slots:[]}
    const data=uniqueConfigJson(raw,1400) as Record<string,unknown>
    if (!data || typeof data!=='object' || !Array.isArray(data.slots) || data.slots.length>3) throw new Error()
    const slots:unknown[]=data.slots
    if (data.version===3) {
      if (Object.keys(data).length!==3 || typeof data.revision!=='number' || !Number.isSafeInteger(data.revision) ||
        data.revision<1 || !validWindowSlots(slots)) throw new Error()
      return {project,raw,revision:data.revision,slots}
    }
    if (Object.keys(data).length!==2) throw new Error()
    if (data.version===2 && validWindowSlots(slots)) return {project,raw,revision:0,slots}
    if (data.version!==1) throw new Error()
    const resolved=slots.map(slot=>{
      if (!hasSlotShape(slot,2)) throw new Error()
      const matches=known.filter(target=>target.workId===slot.target.workId && target.chapterId===slot.target.chapterId)
      if (matches.length!==1 || !isId(matches[0].documentId)) throw new Error()
      return {...slot,target:matches[0]}
    })
    return {project,raw,revision:0,slots:resolved}
  } catch { throw new Error(unavailable) }
}

export function readWindowLayout(project:string, storage?:StoragePort, known:readonly Target[]=[]):Spec[] {
  return windowSnapshot(project,storage,known).slots
}

// Freeze both the observed generation and the proposed value *before* waiting
// for another page. A delayed callback cannot adopt that page's revision.
export async function saveWindowLayout(base:WindowSnapshot, slots:Spec[], storage:StoragePort=localStorage,
  stillActive:()=>boolean=()=>true):Promise<WindowSnapshot>{
  const {project,raw,revision}=base
  if (!isId(project) || !validWindowSlots(slots) || !Number.isSafeInteger(revision+1) || revision<0) {
    throw new Error(unavailable)
  }
  const encoded=JSON.stringify({version:3,revision:revision+1,slots})
  if (encoded.length>1400) throw new Error(unavailable)
  const commit=()=>{
    if (!stillActive() || storage.getItem(key(project))!==raw) throw new Error(conflict)
    try { storage.setItem(key(project),encoded) }
    catch { throw new Error('无法保存辅助窗口布局，请检查本机存储空间和写入权限。') }
    const result=windowSnapshot(project,storage)
    if (result.raw!==encoded) throw new Error(conflict)
    return result
  }
  if(globalThis.navigator?.locks) return navigator.locks.request(key(project),commit)
  // WebViews predating Web Locks use the sole owner window's synchronous path.
  return commit()
}
