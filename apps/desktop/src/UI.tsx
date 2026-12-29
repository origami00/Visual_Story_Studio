import type {CommandId} from './commandSettings/registry'
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { Icon, type IconName } from './Icons'

export type Action = { command?: CommandId; label: string; icon: IconName; execute: () => void; key?: string; disabled?: boolean; separate?: boolean; checked?: boolean }

export function Dialog({ title,children,close,busy,error }: {
  title:string;children:ReactNode;close:()=>void;busy:boolean;error?:string
}) {
  const ref = useRef<HTMLDialogElement>(null)
  useLayoutEffect(() => {
    const el = ref.current!
    el.showModal()
    el.querySelector<HTMLElement>('input,[data-initial]')?.focus()
    return () => el.close()
  }, [])
  return <dialog className="modal" ref={ref} aria-label={title} onCancel={e => { e.preventDefault(); if (!busy) close() }}>
    <div className="modal-title">
      <h2>{title}</h2><button aria-label="关闭对话框" className="tool" disabled={busy} onClick={close}><Icon name="close"/></button>
    </div>
    <div className="modal-content">
      {children}
      {error && <p className="form-error" role="alert">{error}</p>}
    </div>
  </dialog>
}

function Row({action,run}: {action:Action;run:()=>void}) {
  return <button className={'menu-item' + (action.separate ? ' separate' : '')} role="menuitem" aria-label={action.label}
    onClick={run} disabled={action.disabled}>
    <Icon name={action.checked ? 'check' : action.icon} size={15}/>
    <span>{action.label}</span>{action.key && <kbd>{action.key}</kbd>}
  </button>
}

export function Menu({title,commands,busy}:{title:string;commands:Action[];busy:boolean}) {
  const [open,show] = useState(false)
  const ref = useRef<HTMLDivElement>(null)
  const trigger = useRef<HTMLButtonElement>(null)
  function dismiss() { show(false); trigger.current?.focus({preventScroll:true}) }
  useEffect(() => {
    if (!open) return
    function outside(e: PointerEvent) { if (!ref.current?.contains(e.target as Node)) show(false) }
    const close = () => show(false)
    window.addEventListener('pointerdown',outside,true)
    window.addEventListener('blur',close)
    return () => { window.removeEventListener('pointerdown',outside,true); window.removeEventListener('blur',close) }
  },[open])
  useLayoutEffect(() => {
    if (open) ref.current?.querySelector<HTMLButtonElement>('[role=menuitem]:enabled')?.focus()
  },[open])
  return <div className="menu" ref={ref} onKeyDown={e => {
    if (!open) return
    if (e.key === 'Escape' || e.key === 'Tab') { e.preventDefault(); e.stopPropagation(); dismiss(); return }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return
    e.preventDefault()
    const buttons = [...ref.current!.querySelectorAll<HTMLButtonElement>('[role=menuitem]:enabled')]
    const i = buttons.indexOf(document.activeElement as HTMLButtonElement)
    buttons[(i + (e.key === 'ArrowUp' ? -1 : 1) + buttons.length) % buttons.length]?.focus()
  }}>
    <button className="menu-title" aria-haspopup="menu" ref={trigger} aria-expanded={open}
      disabled={busy} onClick={() => show(!open)}>{title}</button>
    {open && <div role="menu" aria-label={title} className="menu-list">
      {commands.map(a => <Row key={a.label} action={a} run={()=>{dismiss();a.execute()}}/>)}
    </div>}
  </div>
}

export function CommandList({ commands, close }: {commands:Action[];close:()=>void}) {
  const [query,change] = useState('')
  const [index,set] = useState(0)
  const root = useRef<HTMLDivElement>(null)
  const needle=query.trim().toLowerCase()
  const shortcut=needle.replace(/(?<=\w)\s*\+\s*(?=\w)/g,' ')
  const matches=commands.filter(a=>!a.disabled&&(a.label.toLowerCase().includes(needle)||
    !!a.key&&a.key.toLowerCase().includes(shortcut)))
  function choose(a:Action) { close(); a.execute() }
  useLayoutEffect(() => { root.current?.querySelector('[aria-selected=true]')?.scrollIntoView({block:'nearest'}) },[index])
  return <>
    <label className="search">
      <Icon name="search"/>
      <input aria-label="查找命令" value={query} onChange={e=>{change(e.target.value);set(0)}}
        onKeyDown={e=>{
          if(e.nativeEvent.isComposing || e.keyCode===229 || !matches.length) return
          if(e.key==='Enter') { e.preventDefault(); if(!e.repeat&&matches[index])choose(matches[index]) }
          if(e.key==='ArrowDown' || e.key==='ArrowUp') {
            e.preventDefault(); set((index+(e.key==='ArrowDown'?1:-1)+matches.length)%matches.length)
          }
        }} placeholder="输入命令名称或快捷键"/>
    </label>
    <div role="listbox" aria-label="命令" className="palette" ref={root}>
      {matches.map((a,i)=><button role="option" aria-selected={index===i} className="menu-item"
        key={a.label} onClick={()=>choose(a)}><Icon name={a.icon}/><span>{a.label}</span><kbd>{a.key}</kbd></button>)}
    </div>
    {!matches.length && <p className="empty-message">没有匹配的命令</p>}
  </>
}
