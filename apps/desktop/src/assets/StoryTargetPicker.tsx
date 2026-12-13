import {useEffect, useState} from 'react'
import {searchAssetTargets, type StoryTarget, type StoryTargetKind} from './api'

interface Props {
  projectId:string
  documentId:string
  kind:StoryTargetKind
  targetId:string
  onSelect:(target?:StoryTarget)=>void
}

// Explicit selection by ID, including when several targets have the same name.
// Paging never changes a selection on behalf of the user.
export function StoryTargetPicker({projectId,documentId,kind,targetId,onSelect}:Props) {
  const [query,setQuery]=useState('')
  const [after,setAfter]=useState<string>()
  const [next,setNext]=useState<string>()
  const [items,setItems]=useState<StoryTarget[]>([])
  const [state,setState]=useState<'loading'|'ready'|'failed'>('loading')
  const [retry,setRetry]=useState(0)
  useEffect(()=>{
    let active=true
    setState('loading')
    const timer=window.setTimeout(()=>{
      void searchAssetTargets({projectId,documentId,targetType:kind,query,afterId:after}).then(page=>{
        if(!active)return
        setItems(values=>after?[...values,...page.items]:page.items)
        setNext(page.nextAfterId??undefined)
        setState('ready')
      },()=>{if(active)setState('failed')})
    },query&&!after?220:0)
    return ()=>{active=false;window.clearTimeout(timer)}
  },[projectId,documentId,kind,query,after,retry])
  const selected=items.find(item=>item.id===targetId)
  return <div className="asset-target-picker">
    <label>查找关联对象<input type="search" value={query} maxLength={160} autoComplete="off" placeholder="输入名称或完整 ID"
      onChange={e=>{
        onSelect()
        setItems([]);setState('loading');setNext(undefined);setAfter(undefined);setQuery(e.currentTarget.value)
      }}/></label>
    <label>引用目标<select aria-label="引用目标" value={targetId} disabled={!items.length}
      onChange={e=>onSelect(items.find(item=>item.id===e.currentTarget.value))}>
      <option value="">选择一个目标</option>
      {items.map(item=><option key={item.id} value={item.id}>{item.title} · {item.id.slice(-8)}</option>)}
    </select></label>
    {selected&&<small className="asset-target-proof">修订 {selected.revision} · {selected.id}</small>}
    <div aria-live="polite">
      {state==='loading'&&<small>正在读取已保存的记录…</small>}
      {state==='ready'&&!items.length&&<small>没有符合条件的记录。</small>}
      {state==='ready'&&next&&<button type="button" onClick={()=>setAfter(next)}>继续加载</button>}
      {state==='failed'&&<button type="button" onClick={()=>setRetry(n=>n+1)}>未能读取，重试</button>}
    </div>
  </div>
}
