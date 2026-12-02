import { useEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { scenes, people, draftStatus } from './story'
import './style.css'

type Modal = 'preview' | 'template' | null
type Copy = { name: string; position: string }
const sequence = (i: number) => String(i + 1).padStart(2, '0')

function Studio() {
  const [global, setGlobal] = useState(false)
  const [theme, setTheme] = useState('浅色')
  const [density, setDensity] = useState('标准')
  const [focus, setFocus] = useState(false)
  const [editor, setEditor] = useState<'正文' | '角色'>('正文')
  const [scene, setScene] = useState(0)
  const [person, setPerson] = useState(0)
  const [secondaryPerson, setSecondaryPerson] = useState(1)
  const [slot, setSlot] = useState<'initial' | 'dual' | 'recovered'>('initial')
  const [drafts, setDrafts] = useState(() => scenes.map(item => item.text))
  const [modal, setModal] = useState<Modal>(null)
  const [position, setPosition] = useState('顶部')
  const [copies, setCopies] = useState<Copy[]>([])
  const [message, setMessage] = useState('')
  const composing = useRef(false)
  const dialog = useRef<HTMLDialogElement>(null)
  const trigger = useRef<HTMLElement | null>(null)
  const editField = useRef<HTMLTextAreaElement>(null)
  const focusButton = useRef<HTMLButtonElement>(null)
  const selected = scenes[scene]
  const status = draftStatus(scene, drafts)
  const dirty = scenes.filter((_, index) => draftStatus(index, drafts) === '未保存')
  const slotOpen = slot === 'dual'

  function openModal(kind: Modal) {
    trigger.current = document.activeElement as HTMLElement
    setPosition('顶部')
    setModal(kind)
  }
  function dismiss() {
    dialog.current?.close()
    setModal(null)
    trigger.current?.focus()
  }
  function toggleFocus() {
    if (composing.current) return
    setFocus(!focus)
    if (!focus && editor === '正文') requestAnimationFrame(() => editField.current?.focus())
    else requestAnimationFrame(() => focusButton.current?.focus())
  }

  useEffect(() => {
    if (modal) dialog.current?.showModal()
  }, [modal])
  useEffect(() => {
    function keyboard(event: KeyboardEvent) {
      if (composing.current || event.isComposing || event.keyCode === 229) {
        // Leave candidate selection and cancellation to the native input method.
        return
      }
      if (event.altKey && event.shiftKey && event.code === 'KeyF' && !global && !modal) {
        event.preventDefault()
        toggleFocus()
      }
    }
    window.addEventListener('keydown', keyboard, true)
    return () => window.removeEventListener('keydown', keyboard, true)
  }, [focus, global, modal, editor])

  return <div className="studio" data-theme={theme} data-density={density}
    onPointerDownCapture={event => {
      if (composing.current && event.target instanceof Element && event.target.closest('button, select, label')) {
        event.preventDefault()
      }
    }}
    onClickCapture={event => {
      if (composing.current && event.target instanceof Element && event.target.closest('button, select, label')) {
        event.preventDefault()
        event.stopPropagation()
      }
    }}
    onCompositionStartCapture={() => { composing.current = true }}
    onCompositionEndCapture={() => { composing.current = false }}>
    <header className="topbar">
      <div className="brand"><span className="brand-icon" aria-hidden="true">◒</span> Visual Story Studio</div>
      <nav aria-label="工作空间"><button aria-pressed={global} onClick={() => setGlobal(true)}>全局工作空间</button><button aria-pressed={!global} onClick={() => setGlobal(false)}>项目工作空间</button></nav>
      <div className="preferences"><label>主题<select value={theme} onChange={e => setTheme(e.target.value)}>{['浅色','深色'].map(v => <option key={v}>{v}</option>)}</select></label><label>密度<select value={density} onChange={e => setDensity(e.target.value)}>{['标准','紧凑','舒适'].map(v => <option key={v}>{v}</option>)}</select></label></div>
    </header>
    <main>
      <div className="mast"><div><div className="context">{global ? '全局工作空间' : '项目工作空间'} <span>/</span> {global ? '项目入口' : '故事开发'}</div><h1>{global ? '工作空间' : '纸月'}</h1></div>
        <div className="tools">{!global && <><button ref={focusButton} aria-pressed={focus} onClick={toggleFocus}>{focus ? '退出专注' : '专注写作'}</button><button onClick={() => setSlot(slotOpen ? 'recovered' : 'dual')}>{slotOpen ? '收回到单屏' : slot === 'recovered' ? '恢复副屏' : '打开模拟副屏'}</button><button className="primary" onClick={() => openModal('preview')}>预览布局</button></>}</div>
      </div>
      {global ? <section className="global panel"><h2>项目</h2><button className="project-card" onClick={() => setGlobal(false)}><strong>纸月</strong><span>4 个场景 · 2 位角色</span><span>进入项目 →</span></button></section> :
      <div className={'workspace' + (focus ? ' focused' : '')}>
        {!focus && <aside className="outline panel"><div className="panel-head"><h2>故事骨架</h2><span>04</span></div><div className="chapter">第一幕　回信</div>
        <div className="scene-list">{scenes.map((s,i) => <button key={s.name} className="scene" aria-pressed={scene === i} onClick={() => {setScene(i);setEditor('正文')}}><span className="scene-index">{sequence(i)}</span><span>{s.name}</span></button>)}</div>
        <div className="chapter">角色索引</div>{people.map((p,i) => <button key={p.name} className="person-row" aria-pressed={editor === '角色' && person === i} onClick={() => {setPerson(i);setEditor('角色')}}><span className="avatar">{p.name[0]}</span>{p.name}</button>)}</aside>}
        <section className="editor panel" aria-label="主编辑器">
          <div className="editor-bar"><div className="switch">{(['正文','角色'] as const).map(name => <button key={name} aria-pressed={editor === name} onClick={() => setEditor(name)}>{name}</button>)}</div><span className="muted">主视图</span></div>
          {editor === '正文' ? <article className="sheet"><div className="folio">第一幕　/　场景 {sequence(scene)}</div><h2>{selected.name}</h2><div className="byline">{selected.place} <span>·</span> {selected.time}</div>
          <textarea ref={editField} aria-label="正文草稿" spellCheck={false} value={drafts[scene]} onChange={e => {const value=e.target.value;setDrafts(previous => previous.map((text,i) => i === scene ? value : text))}}/></article> :
          <article className="sheet"><div className="folio">人物档案　/　{sequence(person)}</div><h2>{people[person].name}</h2><div className="byline">{people[person].job}</div><p>{people[person].note}</p></article>}
          <div className="editor-foot"><span>{editor === '正文' ? status : '角色资料'}</span><span>{editor === '正文' ? drafts[scene].replace(/\s/gu,'').length + ' 字符' : people[person].job}</span></div>
        </section>
        {!focus && <aside className="inspector panel"><div className="panel-head"><h2>属性</h2></div><div className="inspector-body"><h3>{editor === '正文' ? '场景资料' : '人物资料'}</h3><dl><dt>所属项目</dt><dd>纸月</dd><dt>{editor === '正文' ? '地点' : '姓名'}</dt><dd>{editor === '正文' ? selected.place : people[person].name}</dd><dt>{editor === '正文' ? '出场角色' : '身份'}</dt><dd>{editor === '正文' ? selected.role : people[person].job}</dd></dl></div>
        <div className="inspector-body"><h3>布局模板</h3><strong>纸月三栏</strong><p>系统原版 · 工具栏在顶部</p><button onClick={() => openModal('template')}>编辑系统模板</button>{copies.map(copy => <div className="copy" key={copy.name}><strong>{copy.name}</strong><p>来源：纸月三栏 · 工具栏在{copy.position}</p></div>)}</div></aside>}
      </div>}
      {!global && slotOpen && <section className="secondary panel"><div><div className="folio">纸月　/　模拟副屏</div><h2>{people[secondaryPerson].name}</h2></div><label>副屏角色<select value={secondaryPerson} onChange={e => setSecondaryPerson(Number(e.target.value))}>{people.map((p,i) => <option key={p.name} value={i}>{p.name}</option>)}</select></label><p>{people[secondaryPerson].note}</p></section>}
      {!global && slot === 'recovered' && <p className="recovery">已收纳副屏 · 纸月 / {people[secondaryPerson].name}</p>}
    </main>
    <footer><span className="session">浏览器原型 · 临时会话</span><span role="status">{message || (global ? '全局工作空间' : '纸月 · 项目工作空间')}</span></footer>
    {modal && <dialog ref={dialog} aria-labelledby="dialog-title" onCancel={e => {e.preventDefault();if (!composing.current) dismiss()}}>
      <h2 id="dialog-title">{modal === 'preview' ? '布局预览' : '编辑系统模板'}</h2>
      {modal === 'preview' ? <><p>应用“角色专览”将从主视图移除正文编辑器。</p><h3>受影响的正文</h3><ul>{(dirty.length ? dirty : [selected]).map(s => <li key={s.name}>{s.name} · {dirty.includes(s) ? '未保存' : '原始文本'}</li>)}</ul>
      <div className="actions"><button autoFocus onClick={dismiss}>取消并保留</button><button onClick={() => {setMessage('模拟应用失败：目标视图不可用。原布局和草稿已保留。');dismiss()}}>确认移除并模拟失败</button></div></> :
      <><p>系统原版“纸月三栏” · 工具栏在顶部</p><label>工具栏位置<select value={position} onChange={e => setPosition(e.target.value)}><option>顶部</option><option>底部</option></select></label><div className="actions"><button autoFocus onClick={dismiss}>取消</button><button className="primary" onClick={() => {setCopies(prev => [...prev,{name:'纸月三栏 · 用户副本 '+(prev.length+1),position}]);setMessage('已创建用户副本');dismiss()}}>保存用户副本</button></div></>}
    </dialog>}
  </div>
}

createRoot(document.getElementById('root')!).render(<Studio/>)
