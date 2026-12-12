import { useEffect, useLayoutEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { useWriter } from './useWriter'
import { explain, native } from './native'
import { defaultPreferences, limit, stamp, usePreferences } from './settings'
import { Icon, Mark } from './Icons'
import { CommandList, Dialog, Help, Menu, type Action } from './UI'
import { Empty, Library, NewProject, NewWork } from './Library'
import { Writing, saveLabels } from './Writing'
import { EditorActivation } from './Desk'
import './studio.css'

type Popup = 'project' | 'work' | 'commands' | 'help' | 'reset'
const titles = {project:'新建项目',work:'新建作品',commands:'搜索命令',help:'操作与快捷键',reset:'恢复默认布局'}

function Studio() {
  const writer = useWriter()
  const { project, work, busy, ready, error, saving, blockedExit } = writer
  const [prefs, set] = usePreferences()
  const [popup,show] = useState<Popup>()
  const [focus, solo] = useState(false)
  const [find, search] = useState(false)
  const [reset, resetKey] = useState(0)
  const [activation, activate] = useState({ sequence: 0, find: false })
  const [overview, browse] = useState(false)
  const [confirmLoss, askDiscard] = useState(false)
  const modal = !!popup || !!blockedExit
  function activateEditor(find = false) {
    browse(false)
    activate(last => ({ sequence: last.sequence + 1, find }))
  }
  useLayoutEffect(() => {
    if (!work) return
    const frame = requestAnimationFrame(() => {
      const box = activation.find && document.querySelector<HTMLInputElement>('.find-bar input')
      if (box) { box.focus(); box.select() }
      else writer.field.current?.focus({preventScroll:true})
    })
    return () => cancelAnimationFrame(frame)
  }, [activation, work?.documentId, writer.field])
  function open(kind:Popup) {
    if (busy || writer.composing.current) return
    writer.clearError()
    show(kind)
  }
  function dismiss() {
    writer.clearError()
    show(undefined)
  }
  function create() { open(project?'work':'project') }
  function visit(id: string) {
    if (work?.id === id) activateEditor()
    else void writer.select(id, () => { search(false); activateEditor() })
  }
  function focusWriting() {
    if (writer.composing.current || !work) return
    solo(!focus)
    activateEditor()
  }
  function findInText(next:boolean) {
    if (!work) return
    search(next)
    activateEditor(next)
  }
  function leaveProject() {
    void writer.leave('library')
  }
  useEffect(()=>{
    if (!project) { browse(false); search(false); solo(false); askDiscard(false) }
    document.title = (work?.title ? work.title + ' · ' : '') + (project ? project.title + ' · ' : '') + 'vss'
  },[project?.id, work?.id])
  useEffect(()=>{ if(!blockedExit) askDiscard(false) },[blockedExit])

  const file: Action[] = [
    {label:project?'新建作品':'新建项目',icon:project?'filePlus':'folderPlus',key:'Ctrl N',execute:create,disabled:!ready},
    ...(!project ? [{label:'打开项目',icon:'folderOpen' as const, key:'Ctrl O',execute:()=>void writer.open(native.open), disabled:!ready}] : []),
    ...(work ? [
      {label:'保存正文',icon:'save' as const,key:'Ctrl S',execute:()=>void writer.saveNow(), separate:true},
      {label:'另存正文副本',icon:'download' as const,key:'Ctrl Shift S',execute:()=>void writer.exportDraft()},
    ] : []),
    ...(project ? [{label:'关闭项目',icon:'folder' as const, separate:true, execute:leaveProject}] : []),
    {label:'退出 vss',icon:'close',key:'Alt F4',execute:()=>void native.requestExit().catch(e=>writer.fail(explain(e))),separate:true},
  ]
  const view:Action[]=[
    {label:'专注写作',icon:'focus',key:'Alt Shift F',execute:focusWriting,checked:focus,disabled:!work},
    {label:'在正文中查找',icon:'search',key:'Ctrl F',execute:()=>findInText(true),disabled:!work},
    {label:'增大字号',icon:'plus',key:'Ctrl +',execute:()=>set({font:limit(prefs.font+1,14,30)}),disabled:!work||prefs.font>=30,separate:true},
    {label:'减小字号',icon:'minus',key:'Ctrl −',execute:()=>set({font:limit(prefs.font-1,14,30)}),disabled:!work||prefs.font<=14},
    {label:prefs.light?'切换深色主题':'切换浅色主题',icon:prefs.light?'moon':'sun',execute:()=>set({light:!prefs.light})},
    {label:'恢复默认布局',icon:'reset',execute:()=>open('reset'),disabled:!work,separate:true},
  ]
  const help:Action[]=[
    {label:'搜索命令',icon:'search',key:'F3',execute:()=>open('commands')},
    {label:'操作与快捷键',icon:'keyboard',key:'F1',execute:()=>open('help')},
  ]
  const commandList:Action[]=[...file,...view,help[1]]
  useEffect(()=>{
    function onKey(e:KeyboardEvent) {
      const code=e.code
      const composing = writer.composing.current || e.isComposing || e.keyCode === 229
      if (e.ctrlKey && ['KeyR','KeyP','KeyW'].includes(code) || code==='F5') {
        e.preventDefault()
        if (e.ctrlKey && code==='KeyW' && project && !busy && !modal && !composing && !e.repeat)
          leaveProject()
        return
      }
      if (modal || busy || !ready || composing ||
        document.querySelector('dialog[open]') || (e.target as HTMLElement)?.closest?.('.menu-list')) return
      let execute:(()=>void)|undefined
      if (code==='F1') execute=help[1].execute
      if (code==='F3' || (e.ctrlKey && code==='KeyK')) execute=help[0].execute
      if (e.ctrlKey && code==='KeyN') execute=create
      if (e.ctrlKey && code==='KeyO' && !project) execute=()=>void writer.open(native.open)
      if (work) {
        if (e.ctrlKey && code==='KeyS') execute=e.shiftKey?()=>void writer.exportDraft():()=>void writer.saveNow()
        if (e.ctrlKey && code==='KeyF') execute=()=>findInText(true)
        if (e.ctrlKey && ['Equal','NumpadAdd'].includes(code)) execute=view[2].execute
        if (e.ctrlKey && ['Minus','NumpadSubtract'].includes(code)) execute=view[3].execute
        if (e.altKey && e.shiftKey && code==='KeyF') execute=focusWriting
        if (code==='Escape' && !e.defaultPrevented && !document.querySelector('.desk-menu')) {
          if (find) execute=()=>findInText(false)
          else if (focus) execute=focusWriting
        }
      }
      if (execute) { e.preventDefault(); if (!e.repeat) execute() }
    }
    window.addEventListener('keydown',onKey)
    return ()=>window.removeEventListener('keydown',onKey)
  })

  return <div className={'studio' + (focus?' focused':'')} data-theme={prefs.light?'light':'dark'}
    onPointerDownCapture={e=>{
      if (writer.composing.current && (e.target as HTMLElement).closest('button,select,summary')) {
        e.stopPropagation(); e.preventDefault()
      }
    }}
    onClickCapture={e=>{
      if (writer.composing.current && (e.target as HTMLElement).closest('button,select,summary')) {
        e.stopPropagation();e.preventDefault()
      }
    }}>
    {!focus && <header className="topbar">
      <button className="brand" aria-label="项目库" title={project?'关闭当前项目并返回项目库':'项目库'}
        onClick={()=>project?leaveProject():void writer.refreshLibrary()} disabled={!!busy}>
        <Mark/><b>vss</b></button>
      <Menu title="文件" commands={file} busy={!!busy}/>
      <Menu title="视图" commands={view} busy={!!busy}/>
      <Menu title="帮助" commands={help} busy={!!busy}/>
      {project && <nav aria-label="工作区">
        <button aria-pressed={overview || !work} onClick={()=>{search(false);browse(true)}}><Icon name="layers" size={14}/>总览</button>
        <button aria-pressed={!!work && !overview} onClick={()=>work?activateEditor():create()}><Icon name="pen" size={14}/>写作</button>
      </nav>}
      <span className="spacer"/>
      {project && <div className="header-project" title={project.path}>
        <Icon name="folder" size={14}/><span>{project.title}</span>
      </div>}
      <button className="tool" aria-label="搜索命令" title="搜索命令　F3" onClick={()=>open('commands')}><Icon name="search"/></button>
      <button className="tool" aria-label="操作与快捷键" title="操作与快捷键　F1" onClick={()=>open('help')}><Icon name="keyboard"/></button>
    </header>}
    <div className="stage" inert={!!busy}>
      {!project ? <Library writer={writer} create={create} help={()=>open('help')}/> : !work ?
        <Empty create={create} writer={writer}/> :
        <EditorActivation.Provider value={activation.sequence}>
          <Writing writer={writer} prefs={prefs} set={set} create={create} focus={focus} blocked={modal||!!busy||find}
            reset={reset} find={find} search={findInText} onFocus={focusWriting} choose={visit} overview={overview}/>
        </EditorActivation.Provider>}
    </div>
    {error && !modal && <div role="alert" className="notice error">
      <Icon name="warning"/><span>{error}</span><button aria-label="关闭错误提示" onClick={writer.clearError}><Icon name="close"/></button>
    </div>}
    <footer>
      {focus && <button onClick={focusWriting} aria-label="退出专注模式"><Icon name="unfocus" size={14}/>退出专注</button>}
      {busy || writer.message ? <span className="foot-message" role="status" title={busy||writer.message}>{busy || writer.message}</span> :
        work ? <div className="hints"><Icon name="mouse" size={14}/>右键 区域菜单<span>·</span>拖角 拆分 / 合并<span>·</span><kbd>Ctrl Space</kbd>最大化区域</div> :
        <span className="hints"><Icon name="keyboard" size={14}/>Ctrl N　新建{project?'作品':'项目'}{!project&&'　　 Ctrl O　打开项目'}</span>}
      <span className="spacer"/>
      {work && <button className={'save-state ' + saving.status} aria-label="立即保存" onClick={()=>void writer.saveNow()}
        disabled={!!busy} title="立即保存　Ctrl+S">
        <Icon name={saving.status==='error'?'warning':saving.status==='clean'?'checkCircle':'clock'} size={14}/>
        <span role="status">{saveLabels[saving.status]}</span>
        {saving.status==='clean' && <time>{stamp(work.updatedAt)}</time>}
      </button>}
      <span className="scope">vss　·　开发版</span>
    </footer>

    {/* Keep any form beneath the close prompt mounted, including its retry key. */}
    {popup && <Dialog key={popup} title={titles[popup]} close={dismiss} error={blockedExit?'':error} busy={!!busy || !!blockedExit}>
      {popup==='project' && <NewProject writer={writer} cancel={dismiss} created={()=>show('work')}/>}
      {popup==='work' && <NewWork writer={writer} cancel={dismiss} created={()=>{dismiss();search(false);activateEditor()}}/>}
      {popup==='commands' && <CommandList commands={commandList} close={dismiss}/>}
      {popup==='help' && <Help/>}
      {popup==='reset' && <>
        <p>恢复默认三区布局、字号和配色。作品和正文会保留。</p>
        <div className="actions"><button data-initial onClick={dismiss}>取消</button>
          <button className="primary" onClick={()=>{
            set(defaultPreferences);resetKey(n=>n+1);dismiss();activateEditor()
          }}>恢复布局</button>
        </div>
      </>}
      {busy && <p className="dialog-message" role="status">{busy}…</p>}
    </Dialog>}
    {blockedExit && <Dialog key={confirmLoss?'discard':'unsaved'} title={confirmLoss?'放弃未保存的修改？':'正文还没有保存'} busy={!!busy} error={error} close={writer.cancelExit}>
      {confirmLoss ? <p>上次成功保存之后的输入会丢失。请先确认需要的内容已经另存。</p> :
        <p>{explain(saving.error)} 窗口将保留当前正文。</p>}
      {writer.message && <p role="status" className="dialog-message">{writer.message}</p>}
      <div className="actions" inert={!!busy} onKeyDown={e=>{
        if (e.repeat && (e.key==='Enter' || e.code==='Space')) e.preventDefault()
      }}>
        {confirmLoss ? <>
          <button className="danger discard-confirm" onClick={()=>void writer.leave(blockedExit,true)}>确认放弃并关闭</button>
          <button onClick={()=>void writer.exportDraft()}>另存副本</button>
          <button className="primary" data-initial onClick={writer.cancelExit}>继续编辑</button>
        </> : <>
          <button data-initial onClick={writer.cancelExit}>继续编辑</button>
          <button onClick={()=>void writer.exportDraft()}>另存副本</button>
          <button className="primary" onClick={()=>void writer.leave(blockedExit)}>重试并关闭</button>
          <button className="danger" onClick={()=>askDiscard(true)}>放弃修改…</button>
        </>}
      </div>
    </Dialog>}
  </div>
}

createRoot(document.getElementById('root')!).render(<Studio/>)
