import {useEffect,useLayoutEffect,useRef,useState} from 'react'
import {invoke} from '@tauri-apps/api/core'
import {Diagram,type LayoutDialogProps} from '../LayoutTemplateDialog'
import {names,type TaskWindows} from '../layoutTemplates'
import {Icon} from '../Icons'
import {explain} from '../native'
import {capture,checked,layoutPlan,modes,profiles,type Directory,type Edit,type Mode,type Request,type Result} from './model'
import './projectLayouts.css'

type Props=LayoutDialogProps&{controller:TaskWindows;documentId:string;onDevice:()=>void;onClose:()=>void}
type Operation=Edit['kind']|'apply'
const verbs:Record<Operation,string>={
  create:'新建工作空间',add:'另存布局',select:'设为常用布局',prefer:'设为默认空间',
  archive:'归档空间',restore:'恢复空间',apply:'应用到写作区',
}
const warnings:Record<string,string>={
  WORKSPACE_INVALID:'请核对工作空间、布局名称与面板配置。',
  WORKSPACE_SCOPE:'项目或文稿已变化，请返回当前文稿后重新打开。',
  WORKSPACE_CONFLICT:'配置已更改。请先保留需要的说明，再取消本次操作并重新读取。',
  WORKSPACE_UNAVAILABLE:'此布局或关联章节暂不可用，原配置已保留。',
  WORKSPACE_NAME_TAKEN:'名称已使用，请换一个名称。',
  MIGRATION_COMMIT_UNKNOWN:'保存结果未确认。请用相同的请求核对，避免创建两次。',
}
function issue(cause:unknown){
  const message=cause instanceof Error?cause.message:String(cause)
  return warnings[message]??(cause instanceof Error?cause.message:explain(cause))
}

export function ProjectLayouts({controller,documentId,onDevice,onClose,bounds,layouts,save,readError,warning}:Props){
  const {projectId}=controller
  const dialog=useRef<HTMLDialogElement>(null)
  const composing=useRef(false),sending=useRef(false),ticket=useRef(0)
  const [data,show]=useState<Directory>()
  const [spaceId,pick]=useState(''),[layoutId,preview]=useState('')
  const [archived,archive]=useState(false)
  const [operation,ask]=useState<Operation>(),[pending,retain]=useState<Request>()
  const [busy,lock]=useState(false),[error,fail]=useState(''),[message,notify]=useState('')
  const [leaving,confirmLeave]=useState(false)
  const [mode,chooseMode]=useState<Mode>('replace')
  const [withWindows,include]=useState(false)
  const [name,setName]=useState(''),[description,describe]=useState('')
  const [title,rename]=useState(''),[profile,selectProfile]=useState('adaptive')
  const spaceList=data?.spaces.filter(s=>s.archived===archived)??[]
  const space=spaceList.find(s=>s.id===spaceId)??spaceList[0]
  const layout=space?.layouts.find(l=>l.id===layoutId)??space?.layouts[0]
  const geometry=layout?.geometry,slots=geometry?.slots
  const writing=operation==='create'||operation==='add'
  const fixed=!!pending||busy||leaving
  const preparing=!!operation||fixed
  const slotsAllowed=!!slots&&mode==='replace'&&!readError&&layout?.available
  const restoreWindows=withWindows&&slotsAllowed
  const read=async()=>checked(await invoke<Directory>('project_workspace_directory',{projectId,documentId}),projectId)
  async function load(){
    if(sending.current)return
    const id=++ticket.current
    lock(true);fail('');notify('')
    try{
      const next=await read()
      if(ticket.current===id)show(next)
    }catch(cause){if(ticket.current===id)fail(issue(cause))}
    finally{if(ticket.current===id)lock(false)}
  }
  useLayoutEffect(()=>{
    const d=dialog.current!
    d.showModal()
    return ()=>d.close()
  },[])
  useEffect(()=>{void load();return ()=>{++ticket.current}},[projectId,documentId])
  useLayoutEffect(()=>{
    if(operation)dialog.current?.querySelector<HTMLElement>(writing?'.pw-form input':'.pw-cancel')?.focus()
  },[operation,writing])
  useLayoutEffect(()=>{
    if(leaving)dialog.current?.querySelector<HTMLElement>('.pw-back')?.focus()
  },[leaving])
  function choose(id:string,preset='',retired=archived){
    pick(id);preview(preset);archive(retired);include(false);chooseMode('replace');notify('');fail('')
  }
  function edit(op?:Operation){
    if(fixed||composing.current)return
    ask(op);fail('');notify('')
    if(op!=='apply')include(false)
    if(op==='create'||op==='add'){
      setName('');describe('');rename('');selectProfile('adaptive')
    }
  }
  function cancel(){
    if(busy||sending.current||composing.current)return
    if(pending||(writing&&(name||title||description))){confirmLeave(true);return}
    edit()
  }
  function close(){
    if(busy||sending.current||composing.current)return
    if(leaving){confirmLeave(false);return}
    if(operation){cancel();return}
    onClose()
  }
  let issueText=''
  const plan=(()=>{
    try{return geometry?layoutPlan(layouts.active,geometry.tree,mode,bounds):undefined}
    catch(e){issueText=issue(e);return undefined}
  })()
  async function encode(kind:Edit['kind']):Promise<Edit>{
    if(kind==='create'||kind==='add'){
      const slots=withWindows?await controller.capture():undefined
      const preset={name:title.trim(),profile,geometry:capture(layouts.active,slots)}
      return kind==='create'?{kind,name:name.trim(),description,preset}:{kind,id:space.id,preset}
    }
    if(kind==='select')return {kind,id:space.id,layout:layout.id}
    return {kind,id:space.id}
  }
  async function submit(){
    if(!data||!operation||leaving||sending.current||composing.current)return
    const id=++ticket.current
    sending.current=true;lock(true);fail('');notify('')
    let request=pending
    try{
      if(operation==='apply'){
        if(!plan||!layout||!space||archived)throw new Error('WORKSPACE_UNAVAILABLE')
        const fresh=await read()
        if(ticket.current!==id)return
        if(fresh.snapshot!==data.snapshot)throw new Error('WORKSPACE_CONFLICT')
        const current=fresh.spaces.find(s=>s.id===space.id&&!s.archived)?.layouts.find(l=>l.id===layout.id)
        if(!current?.geometry||current.revision!==layout.revision||restoreWindows&&!current.available)throw new Error('WORKSPACE_UNAVAILABLE')
        const applying=layoutPlan(layouts.active,current.geometry.tree,mode,bounds)
        const task=restoreWindows&&current.geometry.slots?{projectId,slots:current.geometry.slots}:undefined
        await save({...layouts,previous:layouts.active,active:applying.next},{temporary:readError,task})
        if(ticket.current===id)onClose()
        return
      }
      request??={projectId,documentId,commandId:crypto.randomUUID(),expectedSnapshot:data.snapshot,edit:await encode(operation)}
      if(ticket.current!==id)return
      const result=await invoke<Result>('mutate_project_workspace',{request})
      if(ticket.current!==id)return
      let next:Directory
      try{
        next=checked(result.directory,projectId)
        const saved=next.spaces.find(s=>s.id===result.id)
        if(!saved||typeof result.replayed!=='boolean'||('id' in request.edit&&request.edit.id!==saved.id)||
          (result.layoutId&&!saved.layouts.some(l=>l.id===result.layoutId))||
          (!result.replayed&&next.snapshot===request.expectedSnapshot))throw new Error()
        choose(saved.id,result.layoutId??'',saved.archived)
      }catch{throw new Error('MIGRATION_COMMIT_UNKNOWN')}
      show(next);ask(undefined);retain(undefined)
      notify(result.replayed?'已核对原操作，显示当前配置。':'已保存项目配置，当前写作区保持原样。')
    }catch(cause){
      if(ticket.current!==id)return
      const code=cause instanceof Error?cause.message:String(cause)
      if(request&&(!Object.hasOwn(warnings,code)||code==='MIGRATION_COMMIT_UNKNOWN')){
        retain(request);fail(warnings.MIGRATION_COMMIT_UNKNOWN)
      }else{retain(undefined);fail(issue(cause))}
    }finally{
      sending.current=false
      if(ticket.current===id)lock(false)
    }
  }
  const removed=plan?.removed.map(v=>names[v.kind])??[]
  const added=plan?.added.map(v=>names[v.kind])??[]
  const changes=plan&&JSON.stringify(plan.next)!==JSON.stringify(layouts.active)
  const permitted=operation==='apply'?!!plan&&(changes||restoreWindows):
    !writing||!!title.trim()&&(operation!=='create'||!!name.trim())
  const confirmation=operation==='apply'?'确认应用':operation==='create'||operation==='add'?'保存到项目':operation?'确认'+verbs[operation]:''
  return <dialog className="layout-templates pw" aria-label="项目工作空间" ref={dialog}
    onCancel={e=>{e.preventDefault();close()}}
    onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}
    onKeyDown={e=>{e.stopPropagation();if(e.key==='Escape'&&(e.nativeEvent.isComposing||e.repeat||e.keyCode===229))e.preventDefault()}}>
    <div className="lt-title">
      <Icon name="panels"/><h2>项目工作空间</h2>
      <button type="button" disabled={preparing} onClick={onDevice}>本机模板</button>
      <button type="button" disabled={preparing} onClick={()=>void load()}>重新读取</button>
      <button type="button" className="tool" aria-label="关闭项目工作空间" disabled={busy} onClick={close}><Icon name="close"/></button>
    </div>
    <div className="lt-scroll" inert={leaving}>
      <div className="pw-grid">
        <div className="lt-list" role="group" aria-label="空间列表" inert={preparing}>
          <div className="pw-tabs">
            <button aria-pressed={!archived} onClick={()=>choose('','',false)}>使用中</button>
            <button aria-pressed={archived} onClick={()=>choose('','',true)}>已归档</button>
          </div>
          {spaceList.map(s=><button type="button" key={s.id} aria-label={s.name} aria-pressed={s===space}
            title={s.name} onClick={()=>choose(s.id)}><span>{s.name}</span>{s.primary&&<small>默认</small>}</button>)}
          {data&&!spaceList.length&&<p>{archived?'没有已归档的空间。':'还没有项目空间。'}</p>}
          <button type="button" disabled={!data} onClick={()=>edit('create')}><Icon name="plus" size={14}/>新建工作空间</button>
        </div>
        <div className="lt-detail">
          {writing?<form aria-label={verbs[operation]} id="pw-save" className="pw-form"
            onSubmit={e=>{e.preventDefault();void submit()}}>
            <h3>{verbs[operation]}</h3>
            {operation==='create'?<>
              <label>工作空间名称<input value={name} placeholder="如 分镜校对" required autoFocus maxLength={80}
                readOnly={fixed} onChange={e=>setName(e.target.value)}/></label>
              <label>用途说明<textarea aria-label="用途说明" value={description} rows={2} maxLength={1000}
                readOnly={fixed} onChange={e=>describe(e.target.value)}/></label>
            </>:<p>保存当前写作区的布局至「{space.name}」，已有布局将保留。</p>}
            <div className="pw-row">
              <label>布局名称<input value={title} placeholder="如 桌面双栏" required maxLength={80}
                readOnly={fixed} onChange={e=>rename(e.target.value)}/></label>
              <label>显示环境<select aria-label="显示环境" value={profile} disabled={fixed} onChange={e=>selectProfile(e.target.value)}>
                {Object.entries(profiles).map(([k,label])=><option key={k} value={k}>{label}</option>)}
              </select></label>
            </div>
            <Diagram layout={layouts.active} bounds={bounds} hidden={[]}/>
            <label className="pw-check">
              <input type="checkbox" checked={withWindows} disabled={fixed} onChange={e=>include(e.target.checked)}/>
              保存本项目的辅助窗口和章节引用
            </label>
            <p>配置随项目保存。系统窗口坐标、文件路径和正文内容不会写入布局。</p>
          </form>:space&&data?<>
            <div className="lt-heading"><strong title={space.name}>{space.name}</strong>
              {space.primary&&<small>项目默认</small>}
              <span className="spacer"/>
              {!archived&&<button type="button" disabled={preparing} onClick={()=>edit('add')}>另存布局</button>}
              <button type="button" disabled={preparing} onClick={()=>edit(archived?'restore':'archive')}>{archived?'恢复空间':'归档空间'}</button>
            </div>
            {space.description&&<p className="pw-description">{space.description}</p>}
            <label className="pw-layout">布局版本
              <select aria-label="布局版本" value={layout?.id??''} disabled={preparing} onChange={e=>choose(space.id,e.target.value)}>
                {space.layouts.map(l=><option key={l.id} value={l.id}>{l.name} · {profiles[l.profile as keyof typeof profiles]}{l.active?' · 常用':''}</option>)}
              </select>
            </label>
            {!geometry?<p role="alert">无法识别这个布局的版本或结构。原始配置已保留，可返回本机模板。</p>:<>
              {!archived&&<div className="pw-modes" role="group" aria-label="应用方式">
                {Object.entries(modes).map(([k,v])=><button type="button" key={k} disabled={preparing} aria-pressed={mode===k}
                  onClick={()=>{chooseMode(k as Mode);include(false);fail('');notify('')}}>{v}</button>)}
              </div>}
              {plan&&<Diagram layout={plan.next} bounds={bounds} hidden={plan.hidden}/>}
              {issueText&&<p role="alert">{issueText}</p>}
              {!archived&&<div className="lt-diff" aria-live="polite">
                {added.length>0&&<p>打开　{added.join('、')}</p>}
                {removed.length>0&&<p className="lt-removal">关闭　{removed.join('、')}</p>}
                {plan?.hidden.length?<p>窗口较小时暂时收起　{plan.hidden.map(v=>names[v.kind]).join('、')}</p>:null}
                {plan&&!changes&&<p>主窗口已是此布局。</p>}
                {slots&&mode==='replace'&&(slotsAllowed?<label className="pw-check">
                  <input type="checkbox" disabled={preparing} checked={withWindows} onChange={e=>include(e.target.checked)}/>
                  {slots.length?'将本项目的辅助窗口替换为保存的 '+slots.length+' 个窗口':'关闭本项目的所有辅助窗口'}
                </label>:<p>关联章节或设备设置不可用，只可应用主窗口。</p>)}
              </div>}
            </>}
            {!archived&&<div className="pw-row">
              <button type="button" disabled={preparing||!layout?.available||layout.active} onClick={()=>edit('select')}>设为常用布局</button>
              <button type="button" disabled={preparing||space.primary||!space.layouts.some(l=>l.active&&l.available)} onClick={()=>edit('prefer')}>设为默认空间</button>
            </div>}
          </>:<div className="pw-note">
            <h3>{data?'从当前布局开始':busy?'正在读取项目配置…':'暂时无法读取配置'}</h3>
            {data&&<><Diagram layout={layouts.active} bounds={bounds} hidden={[]}/>
              <p>把本项目的写作或校对布局保存在项目里。可给同一空间添加多种屏幕布局，切换前逐项预览。</p></>}
          </div>}
        </div>
      </div>
      {(error||warning)&&<p className="lt-warning" role="alert">{error||warning}</p>}
    </div>
    <div className="lt-actions">
      <small role="status">{leaving?(pending?
        '结果仍未确认。退出不会撤销保存，请重开后核对记录再操作。':'将丢弃这次填写的内容，原有布局不受影响。'):pending?'请核对原操作。':operation==='apply'?
        '确认调整上述区域？正文与选区保留。'+(restoreWindows?'此操作会更换辅助窗口。':'辅助窗口保持不变。'):
        operation==='archive'?'归档后可恢复全部布局，当前窗口不变。':
        operation==='restore'?'恢复已保留的布局，不替换当前窗口。':
        operation==='prefer'||operation==='select'?'下次打开项目工作空间时优先预览，当前窗口不变。':
        message||'先预览，再决定是否更改写作区。'}</small>
      {leaving?<>
        <button type="button" className="pw-back" onClick={()=>confirmLeave(false)}>{pending?'返回核对':'继续填写'}</button>
        <button type="button" onClick={()=>{
          if(pending){onClose();return}
          confirmLeave(false);ask(undefined);include(false);fail('')
        }}>{pending?'确认退出':'放弃填写'}</button>
      </>:operation?<>
        <button type="button" className="pw-cancel" disabled={busy} onClick={cancel}>{pending?'稍后核对':'取消'}</button>
        <button type={writing?'submit':'button'} form={writing?'pw-save':undefined} className="lt-apply"
          disabled={busy||!permitted} onClick={writing?undefined:()=>void submit()}>{busy?'正在处理…':pending?'核对保存':confirmation}</button>
      </>:<>
        <button type="button" disabled={busy} onClick={close}>关闭</button>
        <button type="button" disabled={busy||archived||!plan||(!changes&&!restoreWindows)} className="lt-apply" onClick={()=>edit('apply')}>
          {readError?'在此窗口应用':'应用到写作区'}
        </button>
      </>}
    </div>
  </dialog>
}
