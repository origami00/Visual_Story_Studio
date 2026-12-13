import {
  createContext, useContext, useEffect, useLayoutEffect, useRef, useState,
  type PointerEvent as ReactPointerEvent, type ReactNode,
} from 'react'
import {
  GAP, adjacent, arrange, clamp, dockView, fits, joinViews, leaves, maxViews, projected, removeView,
  replace, resize, splitView, uid,
  type Axis, type Gutter, type Node, type Rect, type Region, type View,
} from './layout'
import { Icon, type IconName } from './Icons'
import { initial, LayoutStore, names, type ApplyLayout, type Layouts, type TaskWindows } from './layoutTemplates'
import type { LayoutDialogProps } from './LayoutTemplateDialog'
import {deferredDialog} from './deferredDialog'
import './desk.css'

const LayoutTemplateDialog = deferredDialog<Omit<LayoutDialogProps,'close'> & {onClose:()=>void}>(
  '布局模板', async () => {
    const {LayoutTemplateDialog: Templates} = await import('./LayoutTemplateDialog')
    return ({onClose,...props}) => <Templates {...props} close={onClose}/>
  },
)

export type Pane = View['kind']
export const EditorActivation = createContext(0)
export type HistoryControl = {
  intent?: 'toggle' | 'show' | 'name'
  handled: () => void
  reportVisible: (visible: boolean) => void
}
type Props = {
  focus: boolean
  blocked: boolean
  render: (kind: Pane, id: string, toolbar: boolean, openName?: number, retireReference?:()=>boolean) => ReactNode
  history: HistoryControl
  resetKey: number
  onDialog?: (open:boolean) => void
  taskWindows?: TaskWindows
  editorPaneId?:string
}
const icons: Record<Pane, IconName> = { tree: 'outline', script: 'pen', properties: 'settings', preview: 'book', history: 'history' }

const kindOf = (v: View) => v.kind
const box = (r: Rect) => ({ left: r.x, top: r.y, width: r.width, height: r.height })
const contains = (r: Rect, x: number, y: number) =>
  x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height
const copyKind = (view: View) => view.kind === 'script' ? 'preview' : kindOf(view)
const edges = [
  {axis:'x',before:true,label:'左侧'}, {axis:'x',before:false,label:'右侧'},
  {axis:'y',before:true,label:'上方'}, {axis:'y',before:false,label:'下方'},
] as const
type Edge = typeof edges[number]

type Action = {
  label: string
  icon: IconName
  run: () => void
  hint?: string
  checked?: boolean
  disabled?: boolean
  divider?: boolean
}
type Popup =
  | { title: string; x: number; y: number; items: Action[] }
  | { title: string; text: string; accept: string; run: () => void }

function DeskPopup({ popup, close }: { popup: Popup; close: () => void }) {
  const ref = useRef<HTMLDialogElement>(null)
  useLayoutEffect(() => {
    const dialog = ref.current!
    dialog.showModal()
    if ('items' in popup) {
      dialog.style.left = clamp(popup.x, 5, innerWidth - dialog.offsetWidth - 5) + 'px'
      dialog.style.top = clamp(popup.y, 5, innerHeight - dialog.offsetHeight - 5) + 'px'
      dialog.querySelector<HTMLButtonElement>('[aria-checked=true]')?.focus()
    }
    return () => dialog.close()
  }, [popup])

  return <dialog className={'items' in popup ? 'desk-menu' : 'desk-confirm'} aria-label={popup.title} ref={ref}
    onCancel={close} onClick={e => { if (e.target === e.currentTarget) close() }}
    onKeyDown={e => {
      e.stopPropagation()
      if (!('items' in popup) || !['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return
      e.preventDefault()
      const buttons = Array.from(e.currentTarget.querySelectorAll<HTMLButtonElement>('button:enabled'))
      const index = buttons.findIndex(b => b === document.activeElement)
      const step = e.key === 'ArrowDown' ? 1 : -1
      buttons[e.key === 'Home' ? 0 : e.key === 'End' ? buttons.length - 1 :
        (index + step + buttons.length) % buttons.length]?.focus()
    }}>
    {'items' in popup ? <div role="menu" aria-label={popup.title}>
      {popup.items.map((action, i) =>
        <button key={i} type="button" disabled={action.disabled} data-divider={action.divider}
          aria-label={action.label} aria-description={action.hint}
          role={action.checked === undefined ? 'menuitem' : 'menuitemradio'} aria-checked={action.checked}
          onClick={() => { close(); action.run() }}>
          <Icon name={action.icon}/>{action.label}
          {action.hint && <small>{action.hint}</small>}
          {action.checked && <Icon name="check" size={14}/>}
        </button>)}
    </div> : <div>
      <h2>{popup.title}</h2>
      <p>{popup.text}</p>
      <div className="desk-choices">
        <button type="button" onClick={close}>取消</button>
        <button type="button" onClick={() => { close(); popup.run() }}>{popup.accept}</button>
      </div>
    </div>}
  </dialog>
}

type Cue = { rect: Rect; label: string; join?: boolean; accept?: () => void }
type Drag = { handle: HTMLElement; id: number; update: (e: ReactPointerEvent, finish: boolean) => void }

export function Desk({ focus, blocked, render, resetKey, history, onDialog, taskWindows, editorPaneId }: Props) {
  const activation = useContext(EditorActivation)
  const desk = useRef<HTMLElement>(null)
  const previousReset = useRef(resetKey)
  const hovered = useRef('')
  const active = useRef('script')
  const gesture = useRef<Drag | null>(null)
  const [store] = useState(() => new LayoutStore())
  const [layouts, setLayouts] = useState(store.initial)
  const [warning, warn] = useState(store.warning)
  const [templates, showTemplates] = useState(false)
  const focusAfterSwitch = useRef(false)
  const applyingTask = useRef(false)
  const dialogGuard = useRef(onDialog)
  useLayoutEffect(() => { dialogGuard.current = onDialog }, [onDialog])
  useLayoutEffect(() => {
    dialogGuard.current?.(templates)
    return () => dialogGuard.current?.(false)
  }, [templates])
  const root = layouts.active
  const present = useRef<Layouts|null>(layouts)
  useLayoutEffect(()=>{
    present.current=layouts
    return ()=>{present.current=null}
  },[layouts])
  // A native handoff may complete after a layout replacement. Never apply
  // an earlier tree to a different live desk or close a reused panel ID.
  function retireReference(id:string) {
    if(present.current!==layouts || !leaves(root).some(v=>v.kind==='preview' && v.id===id)) return false
    change(removeView(root,id))
    maximize(undefined)
    active.current='script'
    return true
  }
  const [naming, nameIn] = useState<string>()
  const [bounds, setBounds] = useState({ width: 0, height: 0 })
  const [solo, maximize] = useState<string>()
  const [popup, show] = useState<Popup>()
  const [live, resizePreview] = useState<Node>()
  const [cue, mark] = useState<Cue>()
  const revealAfterFrame = useRef<string | undefined>(undefined)
  const views = leaves(root)
  const primary=views.some(view=>view.id===editorPaneId)?editorPaneId!:"script"
  const layout = live ?? root
  const { width, height } = bounds
  const visible = !focus && !solo && fits(layout, bounds) ? layout
    : projected(layout, width, height, primary, focus ? primary : solo)
  const { areas, gutters } = arrange(visible, width, height)
  const historyArea = areas.find(a => a.view.kind === 'history')?.view
  const hidden = views.filter(view=>!areas.some(area=>area.view.id===view.id))

  // A failed preference write must never prevent ordinary desk operations.
  function change(active: Node) {
    const next = { ...layouts, active }
    setLayouts(next)
    void store.write(next).then(() => warn(undefined), () => warn(store.warning ?? '本次布局调整仅在当前窗口生效。'))
  }
  async function saveLayouts(next: Layouts, options: ApplyLayout = {}) {
    const { task, temporary } = options
    if (task && (temporary || task.projectId !== taskWindows?.projectId))
      throw new Error('该布局的辅助窗口属于其他项目。')
    applyingTask.current = !!task
    try {
      if (!temporary) await store.write(next, task && taskWindows ? () => taskWindows.restore(task.slots) : undefined)
    } finally { applyingTask.current = false }
    setLayouts(next)
    if (!temporary) warn(undefined)
    if (next.active !== root) {
      focusAfterSwitch.current = true
      showTemplates(false)
      maximize(undefined)
      hovered.current = ''
      active.current = 'script'
    }
  }
  // Wait for React to remove the modal and reveal the manuscript, even on a slow frame.
  useLayoutEffect(() => {
    if (!focusAfterSwitch.current || templates || blocked) return
    focusAfterSwitch.current = false
    if (!blocked && !document.querySelector('dialog[open]'))
      desk.current?.querySelector<HTMLTextAreaElement>(`[data-pane="${CSS.escape(primary)}"] textarea`)?.focus({ preventScroll: true })
  }, [templates, blocked])
  useLayoutEffect(()=>{
    const id=revealAfterFrame.current
    if (!id || id!==solo) return
    revealAfterFrame.current=undefined
    desk.current?.querySelector<HTMLButtonElement>(`[data-pane="${CSS.escape(id)}"] .desk-label`)?.focus()
  },[solo])

  function stopDrag() {
    const drag = gesture.current
    if (!drag) return
    gesture.current = null
    if (drag.handle.hasPointerCapture(drag.id)) drag.handle.releasePointerCapture(drag.id)
    resizePreview(undefined)
    mark(undefined)
  }
  useLayoutEffect(() => {
    const host = desk.current!
    function measure() {
      const width = host.clientWidth, height = host.clientHeight
      setBounds(old => width === old.width && height === old.height ? old : { width, height })
    }
    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(host)
    window.addEventListener('blur', stopDrag)
    return () => { observer.disconnect(); window.removeEventListener('blur', stopDrag) }
  }, [])
  useLayoutEffect(() => {
    stopDrag()
    show(undefined)
    if (focus || (blocked && !applyingTask.current) || previousReset.current !== resetKey) showTemplates(false)
    if (focus) maximize(undefined)
    if (previousReset.current !== resetKey) {
      previousReset.current = resetKey
      change(initial)
      maximize(undefined)
      active.current = 'script'
      hovered.current = ''
    }
  }, [bounds, blocked, focus, resetKey])
  // Reveal the manuscript without resetting the split layout or a maximized manuscript.
  useLayoutEffect(() => {
    maximize(id => id === primary ? id : undefined)
  }, [activation])
  useLayoutEffect(() => {
    history.reportVisible(!!historyArea)
  }, [!!historyArea, history.reportVisible])
  useLayoutEffect(() => {
    if (naming) nameIn(undefined)
    if (!history.intent || !width || focus) return
    history.handled()
    // Switch the side editor in place. Add a separate area for a custom
    // layout without properties when the layout has room for another view.
    if (history.intent === 'toggle' && historyArea) {
      change(replace(root,historyArea.id,{ id:historyArea.id, kind:'properties' }))
      maximize(undefined)
      active.current = 'script'
      return
    }
    const existing = historyArea ?? views.find(v=>v.kind==='history')
    const side = views.find(v=>v.kind==='properties')
    const slot = existing ?? side ?? (views.length >= maxViews ? views.find(v=>v.kind!=='script') : undefined)
    const target: View = { id:slot?.id ?? uid(), kind:'history' }
    const next: Node = existing ? root : slot ? replace(root,slot.id,target) :
      { id:uid(),axis:'x',ratio:0.7,first:root,second:target }
    change(next)
    const canShow = fits(next,bounds) || leaves(projected(next,width,height,'script')).some(v=>v.id===target.id)
    maximize(canShow ? undefined : target.id)
    active.current = target.id
    if (history.intent==='name') nameIn(target.id)
    else {
      const source = document.activeElement
      requestAnimationFrame(()=>{
        if (source === document.activeElement && !document.querySelector('dialog[open]')) {
          desk.current?.querySelector<HTMLElement>('[data-kind=history]:not([hidden]) [data-testid=history-search]')?.focus()
        }
      })
    }
  }, [history.intent, width, focus, naming])

  function toggle(id: string) {
    hovered.current = ''
    active.current = id
    maximize(solo ? undefined : id)
  }
  function picker(view: View, x: number, y: number) {
    show({ title: '编辑器类型', x, y, items:
      (Object.keys(names) as Pane[]).map(kind => ({
        label: names[kind], icon: icons[kind], checked: view.kind === kind,
        disabled: (kind === 'script') !== (view.kind === 'script'),
        hint: kind === 'script' ? '固定' : undefined,
        run: () => {
          if (view.kind === kind || kind === 'script' || view.kind === 'script') return
          const next = replace(root, view.id, { id: view.id, kind })
          change(next)
          if (!fits(next, bounds) && !leaves(projected(next, width, height, 'script')).some(v => v.id === view.id))
            maximize(view.id)
        },
      })),
    })
  }
  function split(area: Region, axis: Axis, ratio: number, before: boolean, id: string, kind=copyKind(area.view)): Cue {
    const { view, rect } = area
    const copy = { id, kind }
    const next = splitView(root, view, axis, ratio, before, copy, 'cut-' + id)
    if (solo || views.length >= maxViews || !fits(next, bounds)) {
      return { rect, label: solo ? '请先还原区域' : views.length >= maxViews ? '区域数已达上限' : '空间不足，请先扩大窗口' }
    }
    const target = arrange(next, width, height).areas.find(a => a.view.id === id)!
    return { rect: target.rect, label: (axis === 'x' ? '左右拆分 · ' : '上下拆分 · ') + names[copy.kind],
      accept: () => { change(next); active.current = copy.id } }
  }
  function dock(source:Region,target:Region,edge:Edge,id:string):Cue {
    const next=dockView(root,source.view.id,target.view.id,edge.axis,edge.before,id)
    if (solo || next===root || !fits(next,bounds)) return {rect:target.rect,label:'空间不足，请先扩大窗口'}
    const placed=arrange(next,width,height).areas.find(area=>area.view.id===source.view.id)!
    return {rect:placed.rect,label:'移动到「'+names[target.view.kind]+'」'+edge.label,
      accept:()=>{change(next);active.current=source.view.id}}
  }
  function splitPicker(area:Region,x:number,y:number) {
    const kinds=(Object.keys(names) as Pane[]).filter(kind=>kind!=='script')
    show({title:'选择新面板',x,y,items:kinds.map(kind=>({label:names[kind],icon:icons[kind],run:()=>{
      show({title:'选择拆分位置',x,y,items:edges.map(edge=>{
        const candidate=split(area,edge.axis,.5,edge.before,uid(),kind)
        return {label:'在'+edge.label+'打开',icon:edge.axis==='x'?'splitX':'splitY',disabled:!candidate.accept,
          hint:candidate.accept?undefined:candidate.label,run:()=>candidate.accept?.()}
      })})
    }}))})
  }
  function paneLabel(view:View,pool:View[]) {
    const same=pool.filter(item=>item.kind===view.kind)
    return names[view.kind]+(same.length>1?' '+(same.indexOf(view)+1):'')
  }
  function movePicker(source:Region,x:number,y:number) {
    const choices=areas.filter(area=>area.view.id!==source.view.id)
    show({title:'选择停靠目标',x,y,items:choices.map(target=>({label:paneLabel(target.view,views),icon:icons[target.view.kind],run:()=>{
      show({title:'选择停靠位置',x,y,items:edges.map(edge=>{
        const candidate=dock(source,target,edge,uid())
        return {label:edge.label,icon:edge.axis==='x'?'splitX':'splitY',disabled:!candidate.accept,
          hint:candidate.accept?undefined:candidate.label,run:()=>candidate.accept?.()}
      })})
    }}))})
  }
  function shelf(x:number,y:number) {
    show({title:'收纳区域',x,y,items:hidden.map(view=>({label:paneLabel(view,views),icon:icons[view.kind],run:()=>{
      revealAfterFrame.current=view.id
      hovered.current=''
      active.current=view.id
      maximize(view.id)
    }}))})
  }
  function join(a: Region, b: Region): Cue {
    const [keep, discard] = b.view.kind === 'script' ? [b, a] : [a, b]
    const label = '保留「' + names[kindOf(keep.view)] + '」，关闭「' + names[kindOf(discard.view)] + '」区域'
    const parallel = a.rect.x === b.rect.x && a.rect.width === b.rect.width ||
      a.rect.y === b.rect.y && a.rect.height === b.rect.height
    return { rect: discard.rect, label, join: true, accept: () => show({
      title: '合并区域', accept: '确认合并',
      text: label + '。' + (parallel && areas.length === views.length ? '' : '其余区域将重新排列。') + '作品内容不受影响。',
      run: () => { change(joinViews(root, areas, keep.view, discard.view)); active.current = keep.view.id },
    }) }
  }
  function operations(area: Region, x: number, y: number) {
    const { view, rect } = area
    const items: Action[] = [
      { label: '切换编辑器类型', icon: icons[kindOf(view)], run: () => picker(view, x, y),
        disabled: view.kind === 'script', hint: view.kind === 'script' ? '正文已固定' : undefined },
      { label: solo ? '还原区域' : '最大化区域', icon: solo ? 'unfocus' : 'focus', hint: 'Ctrl+Space', run: () => toggle(view.id) },
    ]
    for (const axis of ['x', 'y'] as const) {
      const cue = split(area, axis, .5, false, uid())
      items.push({ label: axis === 'x' ? '左右拆分' : '上下拆分', divider: axis === 'x',
        hint: cue.accept ? names[copyKind(view)] : cue.label, icon: axis === 'x' ? 'splitX' : 'splitY',
        disabled: !cue.accept, run: () => cue.accept?.() })
    }
    items.push({label:'拆分并选择面板',icon:'panels',disabled:!!solo || views.length>=maxViews,run:()=>splitPicker(area,x,y)})
    items.push({label:'移动区域',icon:'grip',disabled:!!solo || areas.length<2,run:()=>movePicker(area,x,y)})
    const neighbors = areas.filter(a => adjacent(rect, a.rect))
    neighbors.forEach((other, index) => {
      const r = other.rect
      const side = rect.x + rect.width < r.x ? '右' : r.x + r.width < rect.x ? '左' :
        rect.y + rect.height < r.y ? '下' : '上'
      const same = neighbors.filter(a => a.view.kind === other.view.kind)
      const suffix = same.length > 1 ? ' ' + (same.indexOf(other) + 1) : ''
      items.push({ label: '合并' + side + '侧 · ' + names[kindOf(other.view)] + suffix, icon: 'merge', divider: index === 0,
        hint: other.view.kind === 'script' ? '保留正文' : undefined, run: () => join(area, other).accept?.() })
    })
    items.push({ label: '布局模板', icon: 'panels', divider: true, hint: '保存与切换',
      run: () => showTemplates(true) })
    if (view.kind !== 'script') items.push({ label: '关闭区域', icon: 'close', divider: true, run: () => show({
      title: '关闭区域', text: '关闭「' + names[kindOf(view)] + '」区域。作品内容不受影响。', accept: '确认关闭',
      run: () => { change(removeView(root, view.id)); maximize(undefined); active.current = 'script' },
    }) })
    show({ title: '区域操作', x, y, items })
  }

  useEffect(() => {
    function keyboard(e: KeyboardEvent) {
      if (blocked || focus || popup || templates || e.defaultPrevented || e.isComposing || e.keyCode === 229 || e.repeat) return
      if (e.ctrlKey && e.code === 'Space' && e.target instanceof HTMLElement &&
        (e.target.isContentEditable || e.target.closest('textarea, input, select'))) return
      if (gesture.current) {
        if (e.key === 'Escape') { e.preventDefault(); stopDrag() }
        return
      }
      const focused = areas.find(a => a.view.id === active.current)
      const target = areas.find(a => a.view.id === hovered.current) ?? focused ?? areas[0]
      if ((e.ctrlKey && !e.altKey && !e.shiftKey && e.code === 'Space') || (e.key === 'Escape' && solo)) {
        e.preventDefault()
        toggle(solo ?? target.view.id)
      } else if (e.shiftKey && e.key === 'F10') {
        e.preventDefault()
        const region = focused ?? target
        const host = desk.current!.getBoundingClientRect()
        operations(region, host.left + region.rect.x + 8, host.top + region.rect.y + 32)
      }
    }
    window.addEventListener('keydown', keyboard)
    return () => window.removeEventListener('keydown', keyboard)
  })

  function drag(e: ReactPointerEvent<HTMLElement>, update: Drag['update']) {
    if (blocked || focus || gesture.current || e.button !== 0 || !e.isPrimary) return
    e.preventDefault()
    e.currentTarget.setPointerCapture(e.pointerId)
    gesture.current = { handle: e.currentTarget, id: e.pointerId, update }
  }
  function corner(e: ReactPointerEvent<HTMLElement>, area: Region, edge: string) {
    const frame = desk.current!.getBoundingClientRect()
    const id = uid()
    function preview(next: ReactPointerEvent): Cue | undefined {
      const x = next.clientX - frame.left, y = next.clientY - frame.top
      const dx = Math.abs(next.clientX - e.clientX), dy = Math.abs(next.clientY - e.clientY)
      if (Math.max(dx, dy) < 12) return
      const other = areas.find(a => adjacent(area.rect, a.rect) && contains(a.rect, x, y))
      if (other) return join(area, other)
      const { rect } = area
      if (!contains(rect, x, y)) return
      const axis = dx > dy ? 'x' : 'y'
      const ratio = axis === 'x' ? (x - rect.x) / rect.width : (y - rect.y) / rect.height
      return split(area, axis, ratio, edge.includes(axis === 'x' ? 'w' : 'n'), id)
    }
    drag(e, (next, finish) => {
      const nextCue = preview(next)
      if (finish) nextCue?.accept?.()
      else mark(nextCue)
    })
  }
  function dragPane(event:ReactPointerEvent<HTMLElement>,source:Region) {
    const frame=desk.current!.getBoundingClientRect()
    const id=uid()
    const x0=event.clientX,y0=event.clientY
    drag(event,(next,finish)=>{
      const x=next.clientX-frame.left,y=next.clientY-frame.top
      const target=Math.max(Math.abs(next.clientX-x0),Math.abs(next.clientY-y0))>=12
        ? areas.find(area=>area.view.id!==source.view.id && contains(area.rect,x,y)) : undefined
      let proposal:Cue|undefined
      if (target) {
        const dx=(x-target.rect.x)/target.rect.width,dy=(y-target.rect.y)/target.rect.height
        const distances=[dx,1-dx,dy,1-dy]
        proposal=dock(source,target,edges[distances.indexOf(Math.min(...distances))],id)
      }
      if (finish) proposal?.accept?.()
      else mark(proposal)
    })
  }

  function separator(gutter: Gutter) {
    const { node, frame, rect, low, high } = gutter
    const horizontal = node.axis === 'x'
    const value = rect[node.axis] - frame[node.axis]
    const half = ((horizontal ? frame.width : frame.height) - GAP) / 2
    const key = horizontal ? 'clientX' : 'clientY'
    return <div key={node.id} className="desk-gutter" style={box(rect)} role="separator"
      aria-label={horizontal ? '调整左右区域宽度' : '调整上下区域高度'} tabIndex={blocked ? -1 : 0}
      aria-orientation={horizontal ? 'vertical' : 'horizontal'} aria-valuenow={value} aria-valuemin={low}
      aria-valuemax={high} title="拖动调整大小 · 双击均分 · 方向键微调 · 右键查看分隔线操作"
      onPointerDown={e => drag(e, (next, finish) => {
        const length = value + next[key] - e[key]
        if (finish && length === value) return
        const resized = resize(root, gutter, length)
        if (finish) change(resized)
        else resizePreview(resized)
      })}
      onDoubleClick={() => { if (!blocked) change(resize(root, gutter, half)) }}
      onContextMenu={e => {
        if (blocked || gesture.current) return
        e.preventDefault()
        const host = desk.current!.getBoundingClientRect()
        const near = (offset: number) => areas.find(a => contains(a.rect,
          horizontal ? rect.x + offset : e.clientX - host.left,
          horizontal ? e.clientY - host.top : rect.y + offset))
        const first = near(-1), second = near(GAP + 1)
        const items: Action[] = [{ label: '均分区域', icon: horizontal ? 'splitX' : 'splitY',
          run: () => change(resize(root, gutter, half)) }]
        if (first && second) {
          const merge = (a: Region, b: Region, side: string) => {
            if (b.view.kind !== 'script') items.push({ label: '合并 · 保留' + side + '侧' + names[kindOf(a.view)],
              icon: 'merge', run: () => join(a, b).accept?.() })
          }
          merge(first, second, horizontal ? '左' : '上')
          merge(second, first, horizontal ? '右' : '下')
        }
        show({ title: '分隔线操作', x: e.clientX, y: e.clientY, items })
      }}
      onKeyDown={e => {
        if (blocked || gesture.current) return
        const decrease = horizontal ? 'ArrowLeft' : 'ArrowUp'
        const increase = horizontal ? 'ArrowRight' : 'ArrowDown'
        if (![decrease, increase, 'Home', 'End'].includes(e.key)) return
        e.preventDefault()
        const step = e.shiftKey ? 40 : 12
        change(resize(root, gutter, e.key === 'Home' ? low : e.key === 'End' ? high :
          value + (e.key === decrease ? -step : step)))
      }}/>
  }

  return <main className="desk" ref={desk} aria-label="写作工作区"
    onPointerLeave={() => { hovered.current = '' }}
    onPointerMove={e => { if (gesture.current?.id === e.pointerId) gesture.current.update(e, false) }}
    onPointerUp={e => {
      const drag = gesture.current
      if (drag?.id !== e.pointerId) return
      stopDrag()
      drag.update(e, true)
    }}
    onPointerCancel={e => { if (gesture.current?.id === e.pointerId) stopDrag() }}
    onLostPointerCapture={e => { if (gesture.current?.id === e.pointerId) stopDrag() }}>
    {views.map(view => {
      const { id } = view
      const kind = kindOf(view)
      const area = areas.find(a => a.view.id === id)
      // Preserve the draft, filters and reference selection during temporary projections.
      return <section key={id} className="desk-area" data-pane={id} data-kind={kind} hidden={!area}
        aria-label={names[kind] + '区域'} style={area && box(area.rect)}
        onPointerMove={() => { if (!gesture.current) hovered.current = id }}
        onPointerLeave={() => { if (hovered.current === id) hovered.current = '' }}
        onPointerDownCapture={() => { active.current = id }}
        onFocusCapture={() => { active.current = id }}
        onContextMenu={e => {
          if (focus || blocked || !area || e.defaultPrevented ||
            (e.target as Element).closest('textarea, input, select, [contenteditable]')) return
          e.preventDefault()
          operations(area, e.clientX, e.clientY)
        }}>
        <div className="desk-header" onDoubleClick={e => {
          if (!blocked && !focus && !(e.target as Element).closest('button, select, input, label')) toggle(id)
        }}>
          {!focus && <button type="button" className="desk-picker" disabled={blocked}
            aria-label={'编辑器类型 · ' + names[kind]} aria-haspopup="menu" title="切换编辑器类型"
            onClick={e => {
              const rect = e.currentTarget.getBoundingClientRect()
              picker(view, rect.left, rect.bottom + 3)
            }}>
            <Icon name={icons[kind]}/><Icon name="down" size={12}/>
          </button>}
          {focus ? <span className="desk-label">{names[kind]}</span> :
            <button type="button" className="desk-label" disabled={blocked} title="区域操作 · Shift+F10"
              aria-label={names[kind] + '区域操作'} aria-haspopup="menu" onClick={e => {
                const rect = e.currentTarget.getBoundingClientRect()
                if (area) operations(area, rect.left, rect.bottom + 3)
              }}>{names[kind]}</button>}
          {kind === 'script' && !focus && <button type="button" className="tool layout-launch"
            title={warning ?? '布局模板 · 保存与切换'} aria-label="布局模板" aria-haspopup="dialog"
            disabled={blocked} onClick={() => showTemplates(true)}>
            <Icon name={warning ? 'warning' : 'panels'} size={15}/>
          </button>}
          {kind==='script' && !focus && !solo && hidden.length>0 && <button type="button" className="tool desk-shelf"
            aria-label="收纳区域" title="查看窗口缩小时收纳的区域" aria-haspopup="menu" disabled={blocked} onClick={event=>{
              const rect=event.currentTarget.getBoundingClientRect();shelf(rect.left,rect.bottom+3)
            }}><Icon name="layers" size={15}/></button>}
          {area && !focus && !solo && areas.length>1 && <button type="button" className="tool desk-grip"
            aria-label={'拖动'+paneLabel(view,views)+'区域'} title="拖放到目标边缘 · 键盘激活以选择位置"
            disabled={blocked} onPointerDown={event=>dragPane(event,area)} onClick={event=>{
              if (event.detail===0) {const rect=event.currentTarget.getBoundingClientRect(); movePicker(area,rect.left,rect.bottom+3)}
            }}><Icon name="grip" size={14}/></button>}
          <div className="desk-tools">{render(kind, id, true)}</div>
          {solo && !focus && <button type="button" disabled={blocked} className="desk-restore"
            title="还原区域 · Ctrl+Space" aria-label="还原区域" onClick={() => toggle(id)}><Icon name="unfocus"/></button>}
        </div>
        <div className="desk-body">{render(kind, id, false, naming===id ? 1 : 0,kind==='preview'?()=>retireReference(id):undefined)}</div>
        {area && !blocked && !focus && !solo && ['nw', 'ne', 'sw', 'se'].map(edge =>
          <span aria-hidden="true" key={edge} data-corner={edge} className="desk-corner"
            title="向内拖动拆分，拖向相邻区域合并" onPointerDown={e => corner(e, area, edge)}/>)}
      </section>
    })}
    {gutters.map(separator)}
    {cue && <div className="desk-cue" data-join={cue.join} style={box(cue.rect)}><span>{cue.label}</span></div>}
    {popup && <DeskPopup popup={popup} close={() => show(undefined)}/>}
    {templates && <LayoutTemplateDialog layouts={layouts} bounds={bounds} warning={warning}
      readError={!!store.warning} taskWindows={taskWindows}
      save={saveLayouts} onClose={() => showTemplates(false)}/>}
  </main>
}
