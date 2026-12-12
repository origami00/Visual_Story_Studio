import { useMemo, useState } from 'react'
import { Manuscript } from './Manuscript'
import { editorText } from './lineEndings'
import { FindBar } from './FindBar'
import { Icon } from './Icons'
import { Desk, type Pane } from './Desk'
import { explain, type Work } from './native'
import { count, stamp, type Preferences } from './settings'
import type { Writer } from './useWriter'

export const saveLabels = { clean: '已保存', dirty: '未保存', saving: '保存中', error: '保存失败' }

type Props = {
  writer: Writer
  prefs: Preferences
  set: (v: Partial<Preferences>) => void
  create: () => void
  focus: boolean
  blocked: boolean
  reset: number
  find: boolean
  search: (show:boolean) => void
  onFocus: () => void
  choose: (id:string) => void
  overview: boolean
}
function Tree({writer, choose, create}: Pick<Props,'writer'|'choose'|'create'>) {
  const [filter, search] = useState('')
  const [show, toggle] = useState(true)
  const project = writer.project!
  const all = project.works
  const visible = all.filter(w => w.title.toLowerCase().includes(filter.trim().toLowerCase()))
  return <div className="project-tree pane-fill">
    <label className="search">
      <Icon name="search" size={14}/><input type="search" value={filter} placeholder="查找作品" aria-label="查找作品"
        onChange={e=>{search(e.target.value);toggle(true)}}
        onKeyDown={e=>{if(!e.nativeEvent.isComposing && e.key==='Enter' && visible.length) choose(visible[0].id)}}/>
    </label>
    <button className="project-root" aria-expanded={show} title={project.title} onClick={()=>toggle(!show)}>
      <Icon name={show?'down':'right'} size={13}/><Icon name="folderOpen"/><b>{project.title}</b><small>{all.length}</small>
    </button>
    <div className="scroll works">
      {show && visible.map(w=><button key={w.id} className="work-row" title={w.title}
        aria-pressed={w.id===writer.work?.id} onClick={()=>choose(w.id)}>
        <Icon name="document" size={15}/><span>{w.title}</span>
        {w.id===writer.work?.id && writer.saving.status!=='clean' && <i className="modified"/>}
      </button>)}
      {show && !visible.length && <div className="empty-message">找不到作品<button onClick={()=>search('')}>清空搜索</button></div>}
    </div>
    <button className="create-row" onClick={create}><Icon name="plus" size={14}/>新建作品<kbd>Ctrl N</kbd></button>
  </div>
}

function Stats({writer, prefs, set}: Pick<Props,'writer'|'prefs'|'set'>) {
  const item = writer.work!
  const numbers = useMemo(()=>count(item.text),[item.text])
  const saved = writer.saving.status === 'clean'
  return <div className="property-scroll scroll pane-fill">
    <details open>
      <summary><Icon name="down" size={13}/>文稿信息</summary>
      <dl className="details">
        <div><dt>作品</dt><dd>{item.title}</dd></div>
        <div><dt>字符</dt><dd>{numbers.characters.toLocaleString('zh-CN')}</dd></div>
        <div><dt>段落</dt><dd>{numbers.paragraphs}</dd></div>
        <div><dt>上次保存</dt><dd>{stamp(item.updatedAt,true)}</dd></div>
      </dl>
    </details>
    <details open>
      <summary><Icon name="down" size={13}/>项目位置</summary>
      <div className="path-wrap">
        <div className="path-name"><Icon name="folder" size={15}/>{writer.project?.title}</div>
        <div className="real-path" title={writer.project!.path}>{writer.project!.path}</div>
        <span className={'disk-format ' + writer.saving.status}><Icon name={saved?'checkCircle':writer.saving.status==='error'?'warning':'clock'} size={14}/>
          {saved ? '本机磁盘 · 自动保存' : saveLabels[writer.saving.status]}</span>
      </div>
    </details>
    <details open>
      <summary><Icon name="down" size={13}/>编辑器</summary>
      <div className="display-fields">
        <label>字号<select aria-label="正文字号" value={prefs.font} onChange={e=>set({font:Number(e.target.value)})}>
          {Array.from({length:17},(_,i)=><option key={i} value={14+i}>{14+i} px</option>)}
        </select></label>
        <label>主题<select aria-label="主题" value={prefs.light?'light':'dark'} onChange={e=>set({light:e.target.value==='light'})}>
          <option value="dark">深色</option><option value="light">浅色</option>
        </select></label>
        <label className="check"><input type="checkbox" checked={prefs.stats} onChange={e=>set({stats:e.target.checked})}/>显示正文状态栏</label>
      </div>
    </details>
    <button className="subtle export" onClick={()=>void writer.exportDraft()}><Icon name="download" size={15}/>另存正文副本</button>
  </div>
}
function Reference({ project, current, initial }: {project:Work[];current:Work;initial?:string}) {
  const [selected, select] = useState(initial ?? current.id)
  const item = project.find(w=> w.id===selected) ?? current
  return <div className="reference pane-fill">
    <div><select aria-label="对照作品" value={item.id} onChange={e=>select(e.target.value)}>
      {project.map(w=><option key={w.id} value={w.id}>{w.title}</option>)}
    </select><small>只读</small></div>
    <article key={item.id} className="scroll" tabIndex={0}>{item.text || '这部作品还没有正文。'}</article>
  </div>
}
function Overview({ writer, choose, create }: Pick<Props,'writer'|'choose'|'create'>) {
  const project=writer.project!
  return <main className="overview scroll">
    <div className="overview-content">
      <div className="overview-head"><Icon name="folderOpen" size={24}/><h1>{project.title}</h1><span className="spacer"/>
        <button className="primary" onClick={create}><Icon name="plus"/>新建作品</button>
      </div>
      <div className="project-location">{project.path}</div>
      <div className="overview-top"><b>作品</b><span>字符</span><span>上次保存</span><span/></div>
      {project.works.map(item=><button className="overview-row" key={item.id} onClick={()=>choose(item.id)}>
        <span><strong><Icon name="document"/>{item.title}</strong><small>{item.text.trim().split('\n',1)[0] || '空白正文'}</small></span>
        <small>{count(item.text).characters.toLocaleString('zh-CN')}</small>
        <small>{stamp(item.updatedAt,true)}</small>
        <Icon name="right" size={14}/>
      </button>)}
    </div>
  </main>
}
export function Writing(props:Props) {
  const { writer, prefs, set, create, focus, blocked, reset, find, search, onFocus, choose } = props
  const work = writer.work!
  const project = writer.project!
  const [cursor,position] = useState({line:1,column:1,selected:0})
  const amount = useMemo(()=>count(work.text).characters,[work.text])
  const inputText = useMemo(()=>editorText(work.text),[work.text])
  const initial = work.id
  function render(kind:Pane, id:string, tools:boolean) {
    if (tools) {
      if (kind==='tree') return <button className="tool" title="新建作品   Ctrl+N" aria-label="添加作品" onClick={create}><Icon name="plus"/></button>
      if (kind==='properties') return <button className="tool" title="切换主题" aria-label="切换主题" onClick={()=>set({light:!prefs.light})}>
        <Icon name={prefs.light?'moon':'sun'} size={15}/></button>
      if (kind==='preview') return <small>只读</small>
      return <>
        <label className="work-select">
          <span>{work.title}</span><Icon name="down" size={12}/>
          <select aria-label="当前作品" value={work.id} onChange={e=>choose(e.target.value)}>
            {project.works.map(w=><option key={w.id} value={w.id}>{w.title}</option>)}
          </select>
        </label>
        <span className="spacer"/>
        <button className="tool" aria-label="在正文中查找" title="查找正文   Ctrl+F" aria-pressed={find} onClick={()=>search(!find)}><Icon name="search" size={14}/></button>
        <button className="tool" aria-label={focus?'退出专注':'专注写作'} title="切换专注   Alt+Shift+F" onClick={onFocus}>
          <Icon name={focus?'unfocus':'focus'} size={15}/></button>
      </>
    }
    if (kind==='tree') return <Tree writer={writer} choose={choose} create={create}/>
    if (kind==='properties') return <Stats writer={writer} prefs={prefs} set={set}/>
    if (kind==='preview') return <Reference key={id} project={project.works} current={work} initial={initial}/>
    return <div className="paper pane-fill">
      {find && <FindBar docId={work.documentId} field={writer.field} value={inputText} onClose={()=>search(false)}/>}
      <div className="manuscript-head">
        <div className="work-path"><Icon name="book" size={14}/><span>{project.title}</span><Icon name="right" size={12}/>正文</div>
        <h1 title={work.title}>{work.title}</h1>
      </div>
      <Manuscript id={work.documentId} field={writer.field} value={inputText} fontSize={prefs.font}
        onChange={writer.change} onComposition={writer.composition} onCursor={position}/>
      {writer.saving.status==='error' && <div className="save-alert" role="alert">
        <Icon name="warning"/><span>{explain(writer.saving.error)}</span>
        <button onClick={()=>void writer.saveNow()}>重试</button>
        <button onClick={()=>void writer.exportDraft()}>另存副本</button>
      </div>}
      {prefs.stats && !focus && <div className="writing-foot">
        <span>{amount.toLocaleString('zh-CN')} 字符</span>
        {cursor.selected>0 && <span>已选 {cursor.selected}</span>}
        <span className="spacer"/>
        <span>行 {cursor.line}　列 {cursor.column}</span>
      </div>}
    </div>
  }
  if (props.overview) return <Overview writer={writer} choose={choose} create={create}/>
  return <Desk focus={focus} blocked={blocked} resetKey={reset} render={render}/>
}
