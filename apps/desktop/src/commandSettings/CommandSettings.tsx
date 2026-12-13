import {useLayoutEffect,useRef,useState} from 'react'
import {Icon} from '../Icons'
import {assign,available,catalog,chord,defaults,display,ids,limits,listChange,
  type CommandId,type List,type Settings} from './registry'
import {conflict,equal,saveSettings,snapshot,type Snapshot} from './store'

const names={toolbar:'工具栏',menu:'右键菜单'} as const
type Props={profile:Snapshot;install:(next:Snapshot)=>void;onClose:()=>void}
type Intent='reload'|'leave'|'reset'

export function CommandSettings({profile,install,onClose}:Props){
  const dialog=useRef<HTMLDialogElement>(null)
  const composing=useRef(false)
  const saving=useRef(false)
  const [busy,wait]=useState(false)
  const [base,setBase]=useState(profile)
  const [draft,setDraft]=useState<Settings>(profile.settings)
  const [id,select]=useState<CommandId>('project.search')
  const [filter,search]=useState('')
  const [error,fail]=useState('')
  const [capture,listen]=useState(false)
  const [confirm,ask]=useState<Intent>()
  const [only,showAssigned]=useState(false)
  const first=useRef<HTMLInputElement>(null)
  const recorder=useRef<HTMLButtonElement>(null)
  const dirty=!equal(base.settings,draft)
  const old=profile.raw!==base.raw||base.problem!==profile.problem
  const notice=error||base.problem||(old?conflict:'')
  const blocked=busy||!!base.problem||!!confirm
  const key=draft.keys[id]??''
  const matches=ids.filter(command=>{
    const bound=draft.keys[command]
    if(only&&!(bound||draft.toolbar.includes(command)||draft.menu.includes(command)))return false
    return (catalog[command].join(' ')+(bound?' '+display(bound):'')).toLowerCase().includes(filter.trim().toLowerCase())
  })
  useLayoutEffect(()=>{
    const element=dialog.current!
    element.showModal()
    first.current?.select()
    return ()=>element.close()
  },[])
  useLayoutEffect(()=>{
    if(confirm)dialog.current?.querySelector<HTMLElement>('.cmd-continue')?.focus()
    else if(capture)recorder.current?.focus()
  },[confirm,capture])
  function change(make:()=>Settings){
    if(blocked||saving.current)return
    try{setDraft(make());fail('')}catch(reason){fail(reason instanceof Error?reason.message:'无法使用这一配置。')}
  }
  function choose(value:CommandId){
    select(value);listen(false);fail('')
  }
  function resolve(intent:Intent){
    if(saving.current||composing.current)return
    ask(undefined);listen(false);fail('')
    if(intent==='leave'){onClose();return}
    if(intent==='reset'){setDraft(defaults());return}
    const current=snapshot()
    if(current.problem&&dirty){fail(current.problem);return}
    install(current);setBase(current);setDraft(current.settings)
  }
  function request(intent:Intent){
    if(saving.current||composing.current)return
    if(capture){listen(false);return}
    if(confirm){ask(undefined);return}
    if(dirty||intent==='reset')ask(intent)
    else resolve(intent)
  }
  async function save(){
    if(!dirty||blocked||saving.current||composing.current||old)return
    saving.current=true;wait(true);fail('')
    try{
      const next=await saveSettings(base,draft)
      install(next);onClose()
    }catch(reason){
      fail(reason instanceof Error?reason.message:'无法保存，本次更改仍保留在窗口中。')
    }finally{saving.current=false;wait(false)}
  }
  function collection(list:List){
    const ordered=draft[list]
    const index=ordered.indexOf(id)
    const label=names[list]
    return <div className="cmd-collection" key={list}>
      <div className="cmd-line">
        <span>{label}<small>{ordered.length} / {limits[list]}</small></span>
        <button type="button" aria-pressed={index!==-1} disabled={blocked}
          aria-label={(index===-1?'加入':'移出')+label} onClick={()=>change(()=>listChange(draft,list,id))}>
          <Icon name={index===-1?'plus':'check'} size={14}/>{index===-1?'加入':'已加入'}</button>
      </div>
      {!ordered.length?<p>还没有添加命令。</p>:<div className="cmd-chips" aria-label={label+'顺序'} role="group">
        {ordered.map(item=><button type="button" key={item} aria-pressed={item===id}
          onClick={()=>choose(item)}>{catalog[item][0]}</button>)}
      </div>}
      {index>=0&&<div className="cmd-move">
        <button type="button" aria-label={label+'前移'} disabled={blocked||index===0} onClick={()=>change(()=>listChange(draft,list,id,-1))}>
          <Icon name="chevronLeft" size={14}/>前移</button>
        <button type="button" aria-label={label+'后移'} disabled={blocked||index===ordered.length-1} onClick={()=>change(()=>listChange(draft,list,id,1))}>
          后移<Icon name="chevronRight" size={14}/></button>
      </div>}
    </div>
  }
  return <dialog aria-label="自定义常用命令" ref={dialog} className="cmd-dialog"
    onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}
    onCancel={e=>{e.preventDefault();request('leave')}} onKeyDown={e=>{
      e.stopPropagation()
      if(e.nativeEvent.isComposing||composing.current||e.keyCode===229||e.repeat){
        if(e.key==='Escape')e.preventDefault()
        return
      }
      if(capture){
        e.preventDefault()
        if(e.key==='Escape'||e.key==='Tab'){listen(false);return}
        if(['Control','Alt','Shift','Meta','AltGraph'].includes(e.key))return
        const value=chord(e.nativeEvent)
        listen(false)
        if(value)change(()=>assign(draft,id,value))
        else fail('组合键不可用。请从列表选择，或用 Ctrl + Shift + 数字。')
      }
    }}>
    <div className="cmd-heading">
      <Icon name="keyboard"/><h2>自定义常用命令</h2>
      <span className="spacer"/>
      <button type="button" aria-label="关闭命令设置" className="tool" disabled={busy} onClick={()=>request('leave')}><Icon name="close"/></button>
    </div>
    <div className="cmd-body" inert={!!confirm||busy}>
      <div className="cmd-source">
        <input ref={first} type="search" aria-label="筛选可用命令" placeholder="按名称或范围筛选" value={filter} onChange={e=>search(e.target.value)}/>
        <label><input type="checkbox" checked={only} onChange={e=>showAssigned(e.target.checked)}/>只看已配置</label>
        <div role="group" aria-label="命令列表" className="cmd-entries">
          {matches.map(command=><button type="button" key={command} aria-label={catalog[command][0]}
            aria-pressed={command===id} onClick={()=>choose(command)}>
            <span>{catalog[command][0]}</span>
            <small>{draft.keys[command]||catalog[command][1]}</small>
          </button>)}
          {!matches.length&&<p>没有匹配的命令。</p>}
        </div>
      </div>
      <section className="cmd-detail" aria-label="命令设置">
        <div className="cmd-line"><h3>{catalog[id][0]}</h3><span>{catalog[id][1]}</span></div>
        <p>设置仅保存在本机。工具栏在窗口底部，右键或按 Shift + F10 打开菜单。当前范围不可用的命令会隐藏或停用。</p>
        <div className="cmd-assignment">
          <label>附加快捷键<select aria-label="附加快捷键" value={key} disabled={blocked||capture}
            onChange={e=>{const value=e.target.value;change(()=>assign(draft,id,value))}}>
            <option value="">不设置</option>
            {available.map(choice=><option value={choice} key={choice}>{display(choice)}</option>)}
          </select></label>
          <button type="button" ref={recorder} disabled={blocked} aria-pressed={capture}
            onBlur={()=>listen(false)} onClick={()=>listen(!capture)}>{capture?'请按组合键':'录入按键'}</button>
        </div>
        <p>{capture?'按 Esc 取消录入。':'保留系统和编辑器原有快捷键。可用 Ctrl + Shift + 数字。'}</p>
        {collection('toolbar')}
        {collection('menu')}
      </section>
    </div>
    {notice&&!confirm&&<p role="alert" className="cmd-alert">{notice}</p>}
    <div className="cmd-bottom">
      {confirm?<><span role="status">{confirm==='reset'?'恢复内置设置？保存后生效。':
          confirm==='reload'?'重新读取会丢弃当前修改。':'放弃尚未保存的设置？'}</span>
        <span className="spacer"/>
        <button className="cmd-continue" type="button" onClick={()=>ask(undefined)}>继续编辑</button>
        <button type="button" onClick={()=>resolve(confirm)}>{confirm==='reset'?'确认恢复':confirm==='reload'?'确认重新读取':'放弃更改'}</button></>:
        <><button type="button" disabled={blocked} onClick={()=>request('reset')}>恢复默认</button>
        <button type="button" disabled={busy} onClick={()=>request('reload')}>重新读取</button>
        <span className="spacer"/>
        <button type="button" disabled={busy} onClick={()=>request('leave')}>取消</button>
        <button type="button" className="cmd-save" disabled={!dirty||old||blocked||capture} onClick={()=>void save()}>{busy?'正在保存…':'保存设置'}</button></>}
    </div>
  </dialog>
}
