import { leaves, maxViews, replace, validLayout, type Node } from '../layout'
import { planTemplate } from '../layoutTemplates'
import { validWindowSlots } from '../workspaceWindows/layout'
import type { Spec } from '../workspaceWindows/api'

export type Mode='replace'|'inside'|'merge'
export type Geometry={tree:Node;slots?:Omit<Spec,'placement'>[]}
export type Preset={name:string;profile:string;geometry:Geometry}
export type Layout={
  id:string;name:string;profile:string;active:boolean;revision:number;version:number;updatedAt:number
  available:boolean;geometry:Geometry|null
}
export type Space={
  id:string;name:string;description:string;primary:boolean;archived:boolean;revision:number
  updatedAt:number;layouts:Layout[]
}
export type Directory={projectId:string;snapshot:string;spaces:Space[]}
export type Edit={kind:'create';name:string;description:string;preset:Preset}|
  {kind:'add';id:string;preset:Preset}|{kind:'select';id:string;layout:string}|
  {kind:'prefer'|'archive'|'restore';id:string}
export type Request={projectId:string;documentId:string;commandId:string;expectedSnapshot:string;edit:Edit}
export type Result={directory:Directory;id:string;layoutId:string|null;replayed:boolean}

export const profiles={adaptive:'自动适配',single:'单屏',multi:'多屏'}
export const modes={replace:'替换主窗口',inside:'在正文区域展开',merge:'补齐缺少的面板'}

export function capture(tree:Node,slots?:Spec[]):Geometry{
  if(!validLayout(tree)||slots&&!validWindowSlots(slots))throw new Error('WORKSPACE_INVALID')
  // Hardware, absolute coordinates and native handles stay on this device.
  const geometry:Geometry={tree:structuredClone(tree)}
  if(slots)geometry.slots=slots.map(({role,target})=>({role,target:{...target}}))
  return geometry
}

const uuid=/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/
function record(item:Space|Layout){
  return uuid.test(item.id)&&typeof item.name==='string'&&item.name.trim()&&
    Number.isSafeInteger(item.revision)&&item.revision>0&&Number.isSafeInteger(item.updatedAt)&&item.updatedAt>=0
}

export function checked(data:Directory,projectId:string){
  if(data.projectId!==projectId||!uuid.test(projectId)||!/^[0-9a-f]{64}$/.test(data.snapshot)||
      !Array.isArray(data.spaces)||data.spaces.filter(s=>s.primary).length>1)throw new Error('WORKSPACE_SCOPE')
  const keys=new Set<string>()
  for(const space of data.spaces){
    if(!record(space)||keys.has(space.id)||space.primary&&space.archived||typeof space.primary!=='boolean'||
        typeof space.archived!=='boolean'||typeof space.description!=='string'||!Array.isArray(space.layouts)||
        space.layouts.filter(l=>l.active).length>1)throw new Error('WORKSPACE_SCOPE')
    keys.add(space.id)
    for(const layout of space.layouts){
      const geometry=layout.geometry
      if(!record(layout)||keys.has(layout.id)||!Object.hasOwn(profiles,layout.profile)||
        typeof layout.available!=='boolean'||typeof layout.active!=='boolean'||
        !Number.isSafeInteger(layout.version)||layout.version<1||
        (geometry===null?layout.available:(!geometry||layout.version!==1||
          Object.keys(geometry).some(k=>k!=='tree'&&k!=='slots')||!validLayout(geometry.tree)||
          ('slots' in geometry&&(!validWindowSlots(geometry.slots)||geometry.slots.some(s=>'placement' in s)))))){
        throw new Error('WORKSPACE_INVALID')
      }
      keys.add(layout.id)
    }
  }
  return data
}

// A partial projection keeps the surrounding panes (including other previews).
// A merge only adds instances above the existing count for each kind.
export function layoutPlan(current:Node,target:Node,mode:Mode,bounds:{width:number;height:number}){
  if(!validLayout(current)||!validLayout(target))throw new Error('WORKSPACE_INVALID')
  if(mode==='replace')return planTemplate(current,target,bounds)
  const taken=new Set<string>()
  const remember=(n:Node)=>{
    taken.add(n.id)
    if('first' in n){remember(n.first);remember(n.second)}
  }
  remember(current)
  let index=0
  const unique=()=>{
    let id=''
    do{id='layout-'+ ++index}while(taken.has(id))
    taken.add(id)
    return id
  }
  const retained=leaves(current)
  function bind(n:Node):Node|null{
    if('kind' in n){
      if(mode==='merge'){
        const i=retained.findIndex(view=>view.kind===n.kind)
        if(i>=0){retained.splice(i,1);return null}
      }
      return n.kind==='script'?n:{...n,id:unique()}
    }
    const first=bind(n.first),second=bind(n.second)
    if(!first||!second)return first||second
    return {...n,id:unique(),first,second}
  }
  const extra=bind(target)
  const next:Node=!extra?current:mode==='inside'?replace(current,'script',extra):
    {id:unique(),first:current,second:extra,axis:'x',ratio:.68}
  if(!validLayout(next))throw new Error('此次组合超过 '+maxViews+' 个面板或层级限制。请先收起不需要的区域。')
  return planTemplate(current,next,bounds)
}
