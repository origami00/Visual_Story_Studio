import { useLayoutEffect, useRef, useState } from 'react'
import { deferredDialog } from './deferredDialog'
import { Icon } from './Icons'
import { arrange, leaves, measure, type Node, type View } from './layout'
import {
  nameError, nameLimit, names, planTemplate, presets, templatesForProject,
  type ApplyLayout, type Layouts, type TaskWindows, type Template,
} from './layoutTemplates'
import './layoutTemplates.css'
const Recovery=deferredDialog('布局恢复与诊断',()=>import('./layoutRecovery/LayoutRecoveryDialog').then(m=>m.LayoutRecoveryDialog))
const Exchange=deferredDialog('布局安全交换',()=>import('./layoutExchange/LayoutExchangeDialog').then(m=>m.LayoutExchangeDialog))

export type LayoutDialogProps = {
  layouts: Layouts
  bounds: { width: number; height: number }
  warning?: string
  readError: boolean
  taskWindows?: TaskWindows
  save: (next: Layouts, options?: ApplyLayout) => Promise<void>
  close: () => void
}

function labels(views: View[]) {
  const kinds = [...new Set(views.map(v => v.kind))]
  return kinds.map(kind => {
    const count = views.filter(v => v.kind === kind).length
    return names[kind] + (count > 1 ? ' × ' + count : '')
  }).join('、')
}

/** Fit the whole tree into the drawing. Stripes mark panes tucked away by the current window. */
export function Diagram({ layout, hidden, bounds }: { layout: Node; hidden: View[]; bounds: LayoutDialogProps['bounds'] }) {
  const [minWidth, minHeight] = measure(layout)
  const width = Math.max(bounds.width, minWidth), height = Math.max(bounds.height, minHeight)
  const { areas } = arrange(layout, width, height)
  return <div className="lt-diagram" role="img" aria-label={'布局预览，' + labels(leaves(layout))}>
    {areas.map(({ view, rect }) => <span key={view.id} data-script={view.kind === 'script'}
      data-tucked={hidden.includes(view)} title={names[view.kind]}
      style={{ left: rect.x / width * 100 + '%', width: rect.width / width * 100 + '%',
        top: rect.y / height * 100 + '%', height: rect.height / height * 100 + '%' }}>
      <b>{names[view.kind]}</b>
    </span>)}
  </div>
}

const ProjectLayouts = deferredDialog('项目工作空间', () => import('./projectWorkspaces/ProjectLayouts').then(m=>m.ProjectLayouts))
export function LayoutTemplateDialog(props:LayoutDialogProps) {
  const [project,setProject] = useState(false)
  const doc=props.taskWindows?.documentId
  if (project && doc && props.taskWindows) {
    return <ProjectLayouts key={props.taskWindows.projectId+doc} {...props} controller={props.taskWindows}
      documentId={doc} onDevice={()=>setProject(false)} onClose={props.close}/>
  }
  return <DeviceLayouts {...props} onProject={doc?()=>setProject(true):undefined}/>
}

function DeviceLayouts({ layouts, bounds, warning, readError, taskWindows, save, close, onProject }: LayoutDialogProps & {onProject?:()=>void}) {
  const dialog = useRef<HTMLDialogElement>(null)
  const composing = useRef(false)
  const [selected, select] = useState(presets[0].name)
  const [name, setName] = useState('')
  const [error, report] = useState('')
  const [message, notify] = useState('')
  const [pending, setPending] = useState(false)
  const [exchanging,setExchanging]=useState(false)
  const [recovering,setRecovering]=useState(false)
  const [includeWindows, include] = useState(false)
  const [confirm, ask] = useState<'switch' | 'delete'>()
  const last: Template[] = layouts.previous ? [{ name: '上次布局', layout: layouts.previous }] : []
  const available = templatesForProject(layouts.templates, taskWindows?.projectId)
  const current = [...presets, ...last, ...available].find(t => t.name === selected) ?? presets[0]
  const custom = layouts.templates.includes(current)
  const plan = planTemplate(layouts.active, current.layout, bounds)
  const changed = JSON.stringify(layouts.active) !== JSON.stringify(plan.next)
  const switching = confirm === 'switch'
  useLayoutEffect(() => {
    const element = dialog.current!
    element.showModal()
    return () => element.close()
  }, [])
  useLayoutEffect(() => {
    const selector = confirm ? '.lt-cancel' : '[aria-pressed=true]'
    dialog.current?.querySelector<HTMLButtonElement>(selector)?.focus()
  }, [confirm, selected])
  useLayoutEffect(() => {
    if (error) dialog.current?.querySelector('[role=alert]')?.scrollIntoView({ block: 'nearest' })
  }, [error])

  function choose(item: Template) {
    if (composing.current || pending) return
    select(item.name)
    report('')
    notify('')
  }
  function dismiss() {
    if (pending || composing.current || exchanging || recovering) return
    if (confirm) { ask(undefined); report('') }
    else close()
  }
  async function submit(action: 'save' | 'delete' | 'switch') {
    if (pending || composing.current || (readError && action !== 'switch')) return
    const title = name.trim()
    report('')
    notify('')
    if (action === 'save') {
      const issue = nameError(title, layouts.templates)
      if (issue) { report(issue); return }
    }
    const next = { ...layouts }
    if (action === 'delete') next.templates = layouts.templates.filter(t => t !== current)
    if (action === 'switch') {
      next.previous = layouts.active
      next.active = plan.next
    }
    setPending(true)
    try {
      if (action === 'save') {
        const template: Template = { name: title, layout: layouts.active }
        if (includeWindows && taskWindows) {
          template.task = { projectId: taskWindows.projectId, slots: await taskWindows.capture() }
        }
        next.templates = [...layouts.templates, template]
      }
      await save(next, action === 'switch' ? { task: current.task, temporary: readError } : undefined)
      if (action === 'save') {
        select(title)
        setName('')
        include(false)
        notify('已保存当前布局。')
      } else if (action === 'delete') {
        select(presets[0].name)
        notify('已删除模板。当前布局保留。')
      }
      ask(undefined)
    } catch (cause) {
      report(cause instanceof Error && !(cause instanceof DOMException)
        ? cause.message : '无法保存本机布局。请检查可用空间后重试。')
    } finally { setPending(false) }
  }
  function list(items: readonly Template[]) {
    return items.map(item => <button type="button" key={item.name} aria-pressed={current === item}
      aria-label={item.name} title={item.name} disabled={pending} onClick={() => choose(item)}>
      <Icon name={last.includes(item) ? 'undo' : layouts.templates.includes(item) ? 'grid' : 'panels'} size={15}/>
      <span>{item.name}</span>
    </button>)
  }
  return <dialog className="layout-templates" aria-label="布局模板" ref={dialog}
    onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}
    onPointerDownCapture={e=>{if(composing.current && (e.target as HTMLElement).closest('button')) e.preventDefault()}}
    onCancel={e => { e.preventDefault(); dismiss() }}
    onKeyDown={e => {
      e.stopPropagation()
      if (e.key === 'Escape' && (e.nativeEvent.isComposing || e.keyCode === 229)) e.preventDefault()
    }}>
    <div className="lt-title">
      <Icon name="panels"/><h2>布局模板</h2>
      {onProject && <button type="button" disabled={pending||!!confirm||!!name} onClick={()=>{if(!composing.current)onProject()}}>项目工作空间</button>}
      <button type="button" aria-label="关闭布局模板" className="tool" disabled={pending} onClick={dismiss}>
        <Icon name="close"/>
      </button>
    </div>
    <div className="lt-scroll">
      <div className="lt-main">
        <div className="lt-list" role="group" aria-label="可用布局" inert={!!confirm}>
          <small>预设</small>{list(presets)}
          {last.length > 0 && <><small>恢复</small>{list(last)}</>}
          {available.length > 0 && <><small>我的模板</small>{list(available)}</>}
        </div>
        <div className="lt-detail">
          <div className="lt-heading">
            <strong>{current.name}</strong>
            {custom && !readError && !confirm && <button type="button" className="tool" aria-label="删除模板" title="删除模板"
              disabled={pending} onClick={() => { report(''); notify(''); ask('delete') }}><Icon name="trash" size={15}/></button>}
          </div>
          <Diagram layout={plan.next} bounds={bounds} hidden={plan.hidden}/>
          {confirm === 'delete' ? <p>删除这个模板？当前布局和作品内容都会保留。</p> :
            <div className="lt-diff" aria-live="polite">
              {plan.added.length > 0 && <p>将打开　{labels(plan.added)}</p>}
              {plan.removed.length > 0 && <p className="lt-removal">将关闭　{labels(plan.removed)}</p>}
              {!changed && !current.task && <p>当前已使用此布局。</p>}
              {changed && !plan.added.length && !plan.removed.length && <p>仅调整区域的位置和大小。</p>}
              {plan.hidden.length > 0 && <p>窗口较小，暂时收起{labels(plan.hidden)}。放大窗口可见。</p>}
              {current.task && <p>{current.task.slots.length > 0
                ? '将当前辅助窗口替换为此任务的 ' + current.task.slots.length + ' 个窗口。'
                : '将关闭当前项目的所有辅助窗口。'}</p>}
            </div>}
        </div>
      </div>
      {!confirm && !readError && <div className="lt-save">
        <label htmlFor="lt-name">保存副本</label>
        <input id="lt-name" aria-label="模板名称" placeholder="为当前布局命名" maxLength={nameLimit}
          autoComplete="off" disabled={pending} value={name}
          onChange={e => { setName(e.target.value); report(''); notify('') }}
          onKeyDown={e => {
            if (e.key === 'Enter' && !e.nativeEvent.isComposing && e.keyCode !== 229 && !e.repeat) {
              e.preventDefault()
              void submit('save')
            }
          }}/>
        <button type="button" disabled={pending} onClick={() => void submit('save')}><Icon name="save" size={14}/>保存当前布局</button>
        {taskWindows && <label className="lt-task">
          <input type="checkbox" checked={includeWindows} disabled={pending} onChange={e=>include(e.target.checked)}/>
          连同本项目辅助窗口
        </label>}
      </div>}
      {(error || warning) && <p className="lt-warning" role="alert">{error || warning}</p>}
    </div>
    <div className="lt-actions">
      <small role="status">{switching ? '确认切换？正文和选区会保留。' :
        confirm ? '删除后无法撤销。' : message || '模板保存区域、尺寸和所选的辅助窗口位置。'}</small>
      {confirm ? <>
        <button type="button" key="confirm" className={switching ? 'lt-apply' : 'lt-delete'} disabled={pending}
          onClick={() => void submit(confirm)}>{switching ? '确认切换' : '确认删除'}</button>
        <button type="button" key="cancel" className="lt-cancel" disabled={pending} onClick={dismiss}>取消</button>
      </> : <>
        <button type="button" disabled={pending} onClick={()=>setRecovering(true)}>布局恢复与诊断</button>
        <button type="button" disabled={pending} onClick={()=>setExchanging(true)}>安全导入导出</button>
        <button type="button" key="close" disabled={pending} onClick={dismiss}>关闭</button>
        <button type="button" key="preview" className="lt-apply" disabled={pending || (!changed && !current.task)} onClick={() => {
          if (plan.removed.length || current.task) { report(''); notify(''); ask('switch') }
          else void submit('switch')
        }}>{readError ? '在此窗口应用' : '应用布局'}</button>
      </>}
    </div>
    {recovering&&<Recovery bounds={bounds} readOnlySession={readError} onClose={()=>setRecovering(false)}/>}
    {exchanging&&<Exchange source={current} layouts={layouts} readError={readError} save={save} onClose={()=>setExchanging(false)} saved={title=>{select(title);notify('已新增本机模板，当前布局保留。')}}/>}
  </dialog>
}
