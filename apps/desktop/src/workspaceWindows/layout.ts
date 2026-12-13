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

export function readWindowLayout(project:string, storage:StoragePort = localStorage, known:readonly Target[]=[]): Spec[] {
  if (!isId(project)) throw new Error(unavailable)
  try {
    const encoded = storage.getItem(key(project))
    if (encoded===null) return []
    if (encoded.length>1400) throw new Error()
    const data = JSON.parse(encoded)
    if (!data || Object.keys(data).length!==2 ||
      !Array.isArray(data.slots) || data.slots.length>3) throw new Error()
    const slots:unknown[]=data.slots
    if (data.version===2 && validWindowSlots(slots)) return slots
    if (data.version!==1) throw new Error()
    return slots.map(slot=>{
      if (!hasSlotShape(slot,2)) throw new Error()
      const matches=known.filter(target=>target.workId===slot.target.workId && target.chapterId===slot.target.chapterId)
      if (matches.length!==1 || !isId(matches[0].documentId)) throw new Error()
      return {...slot,target:matches[0]}
    })
  } catch { throw new Error(unavailable) }
}

export function writeWindowLayout(project:string, slots:Spec[], storage:StoragePort = localStorage, known:readonly Target[]=[]) {
  readWindowLayout(project,storage,known)
  if (!validWindowSlots(slots)) throw new Error(unavailable)
  storage.setItem(key(project),JSON.stringify({version:2,slots}))
}
