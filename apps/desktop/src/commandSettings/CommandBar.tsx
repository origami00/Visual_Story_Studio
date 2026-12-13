import {useEffect,useLayoutEffect,useRef,useState} from 'react'
import {Icon} from '../Icons'
import type {Action} from '../UI'
import {display,type CommandId,type Settings} from './registry'
import {snapshot,storageKey,type Snapshot} from './store'
import './commands.css'

export function useBindings(){
  const [profile,install]=useState<Snapshot>(()=>snapshot())
  const [customizing,show]=useState(false)
  useEffect(()=>{
    function changed(e:StorageEvent){
      if(e.key===null||e.key===storageKey)install(snapshot())
    }
    window.addEventListener('storage',changed)
    return ()=>window.removeEventListener('storage',changed)
  },[])
  return {profile,install,customizing,show}
}

type Props={
  active:Map<CommandId,Action>;settings:Settings;blocked:boolean;warning?:string;customize:()=>void
}

export function CommandBar({active,settings,blocked,warning,customize}:Props){
  const [open,show]=useState(false)
  const host=useRef<HTMLDivElement>(null)
  const more=useRef<HTMLButtonElement>(null)
  const menu=useRef<HTMLDivElement>(null)
  const items=menuItems(settings.menu,active)
  const pins=menuItems(settings.toolbar,active)

  function dismiss(){
    show(false)
    more.current?.focus({preventScroll:true})
  }
  useLayoutEffect(()=>{
    if(blocked)show(false)
    else if(open)menu.current?.querySelector<HTMLElement>('button:enabled')?.focus({preventScroll:true})
  },[open,blocked])
  useEffect(()=>{
    if(!open)return
    const hide=()=>show(false)
    function outside(e:PointerEvent){if(!host.current?.contains(e.target as Node))hide()}
    window.addEventListener('pointerdown',outside,true)
    window.addEventListener('blur',hide)
    return ()=>{
      window.removeEventListener('pointerdown',outside,true)
      window.removeEventListener('blur',hide)
    }
  },[open])

  function run(a:Action){
    if(!blocked&&!a.disabled){
      if(open)dismiss()
      a.execute()
    }
  }
  return <div className="cmd-bar" ref={host} role="group" aria-label="常用工具"
    onContextMenu={e=>{e.preventDefault();if(!blocked)show(true)}}
    onKeyDown={e=>{
      if(e.nativeEvent.isComposing||e.keyCode===229||blocked)return
      if((e.shiftKey&&e.key==='F10')||e.key==='ContextMenu'){
        e.preventDefault();e.stopPropagation();show(true);return
      }
      if(!open)return
      if(e.key==='Escape'||e.key==='Tab'){
        if(e.key==='Escape')e.preventDefault()
        e.stopPropagation();dismiss();return
      }
      if(['ArrowDown','ArrowUp','Home','End'].includes(e.key)&&menu.current){
        e.preventDefault();e.stopPropagation()
        const buttons=[...menu.current.querySelectorAll<HTMLButtonElement>('button:enabled')]
        const idx=buttons.indexOf(document.activeElement as HTMLButtonElement)
        buttons[e.key==='Home'?0:e.key==='End'?buttons.length-1:
          (idx+(e.key==='ArrowUp'?-1:1)+buttons.length)%buttons.length]?.focus()
      }
    }}>
    <button type="button" className="tool" ref={more} aria-label="常用命令" aria-expanded={open}
      title={warning??'常用命令 · 右键或 Shift+F10'} aria-haspopup="menu" disabled={blocked} onClick={()=>show(!open)}>
      <Icon name={warning?'warning':'panels'} size={14}/>
    </button>
    {pins.map(([id,a])=><button key={id} type="button" className="tool" disabled={blocked||a.disabled}
      aria-label={'常用 · '+a.label} aria-pressed={a.checked} title={a.label+(a.key?'　'+a.key:'')}
      onClick={()=>run(a)}><Icon name={a.icon} size={14}/></button>)}
    {open&&!blocked&&<div className="cmd-pop menu-list" role="menu" aria-label="常用命令" ref={menu}>
      {items.map(([id,a])=><button type="button" role="menuitem" key={id}
        className="menu-item" aria-label={a.label} disabled={a.disabled} onClick={()=>run(a)}>
        <Icon name={a.checked?'check':a.icon} size={15}/><span>{a.label}</span>
        {settings.keys[id]&&<kbd>{display(settings.keys[id])}</kbd>}
      </button>)}
      <button role="menuitem" type="button" className={'menu-item'+(items.length?' separate':'')}
        onClick={()=>{dismiss();customize()}}><Icon name="keyboard" size={15}/><span>自定义常用命令</span></button>
    </div>}
  </div>
}

function menuItems(ids:CommandId[],active:Map<CommandId,Action>){
  const result:[CommandId,Action][]=[]
  for(const id of ids){
    const action=active.get(id)
    if(action)result.push([id,action])
  }
  return result
}
