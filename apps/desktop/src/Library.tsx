import { useEffect, useRef, useState, type FormEvent } from 'react'
import { Icon, Mark } from './Icons'
import { native, type Choice } from './native'
import type { Writer } from './useWriter'
import { filterProjects, ProjectPreferences } from './projectCenter/catalog'
import ferryImage from './ferry.webp'

export function Library({ writer, create, help, openCenter }:
  {writer: Writer; create: () => void; help: () => void; openCenter: () => void}) {
  const disabled = !!writer.busy || !writer.ready
  const visible = filterProjects(writer.library, new ProjectPreferences().initial, 'all', '')
  return <main className="library">
    <section className="start" aria-label="项目库">
      <div className="poster">
        <img src={ferryImage} alt="" draggable={false}/>
        <div className="wordmark"><Mark/><strong>vss</strong></div>
        <span className="dev-badge">Visual Story Studio</span>
      </div>
      <div className="start-content">
        <section className="start-side">
          <h2>开始</h2>
          <button className="launch highlight" disabled={disabled} onClick={create}>
            <Icon name="folderPlus" size={18}/>新建项目<kbd>Ctrl N</kbd>
          </button>
          <button className="launch" disabled={disabled} onClick={() => void writer.open(native.open)}>
            <Icon name="folderOpen" size={18}/>打开项目<kbd>Ctrl O</kbd>
          </button>
          <button className="launch" disabled={disabled} onClick={openCenter}>
            <Icon name="layers" size={18}/>本机项目中心
          </button>
          <button className="launch" onClick={help}><Icon name="keyboard" size={18}/>快捷键<kbd>F1</kbd></button>
        </section>
        <section className="recent-list">
          <div className="recent-head">
            <h2>本机项目</h2><span className="spacer"/>
            <button className="tool" title="刷新项目列表" aria-label="刷新项目列表" disabled={disabled}
              onClick={() => { writer.clearError(); void writer.refreshLibrary() }}><Icon name="refresh" size={14}/></button>
          </div>
          <div className="recent-scroll">
            {visible.length ? visible.map(item => <button key={item.id}
              className="recent" disabled={disabled} onClick={() => void writer.openRecent(item)}
              title={item.path}>
              <Icon name="book" size={18}/>
              <span><strong>{item.title}</strong><small>{item.path}</small></span>
              <Icon name="right" size={14}/>
            </button>) : <div className="empty-recent">
              <Icon name="folder" size={26}/>
              <strong>{writer.ready ? writer.library.length ? '没有显示的本机项目' : '还没有本机项目' : '正在连接桌面服务'}</strong>
              <span>{writer.ready ? writer.library.length ? '可在本机项目中心查看已隐藏的项目。' : '选一个空文件夹，开始创作第一部作品。' : '请稍候'}</span>
            </div>}
          </div>
        </section>
      </div>
      <div className="start-foot"><Icon name="saved" size={14}/>正文保存在所选文件夹<span>Windows</span></div>
    </section>
  </main>
}

export function NewProject({ writer, cancel, created }: {writer: Writer; cancel:()=>void;created:()=>void}) {
  const [chosen, pick] = useState<Choice | null>()
  const [typedName, setName] = useState<string>()
  const name = typedName ?? chosen?.name.slice(0,100) ?? ''
  const busy = !!writer.busy
  const nameInput = useRef<HTMLInputElement>(null)
  // Keep the token until Rust confirms its release, even if the UI has cleared it.
  const pending = useRef<string | null>(null)
  async function release() {
    const token = pending.current
    if (!token) return
    await native.cancel(token)
    if (pending.current === token) pending.current = null
  }
  useEffect(() => () => { void release().catch(() => {}) }, [])
  function choose() {
    void writer.run('正在选择位置', async () => {
      pick(null)
      if (!name.trim()) setName(undefined)
      await release()
      if (!nameInput.current) return false
      const next = await native.pick()
      if (!next) return false
      pending.current = next.selection
      if (!nameInput.current) {
        await release()
        return false
      }
      pick(next)
      return true
    }, () => requestAnimationFrame(() => { nameInput.current?.focus(); nameInput.current?.select() }))
  }
  function submit(e: FormEvent) {
    e.preventDefault()
    if (!chosen || chosen.selection !== pending.current || !name.trim() || busy) return
    void writer.open(async () => {
      try {
        const project = await native.create(chosen.selection, name.trim())
        pending.current = null
        return project
      } catch (reason) {
        pick(null)
        await release().catch(() => {})
        throw reason
      }
    }, created)
  }
  return <form onSubmit={submit} onReset={e=>{e.preventDefault();if (!busy) cancel()}}>
    <label className="form-row"><span>项目名称</span>
      <input autoFocus ref={nameInput} aria-label="项目名称" placeholder="输入项目名称" maxLength={100} autoComplete="off"
        value={name} disabled={busy} onChange={e => { setName(e.target.value); writer.clearError() }}/>
    </label>
    <div className="form-row">
      <span>项目位置</span>
      <button type="button" className="folder-field" aria-label="选择空文件夹" disabled={busy} onClick={choose}>
        <Icon name="folderOpen"/><span>{chosen?.path || '选择空文件夹…'}</span>
      </button>
    </div>
    <p className="form-hint">{chosen === null && !busy
      ? '当前未选择位置。请重新选择本机 NTFS 磁盘上可写的空文件夹，再创建项目。'
      : '请选择本机 NTFS 磁盘上的空文件夹，项目将直接保存在这里。已有内容不会被覆盖。'}</p>
    <div className="actions">
      <button type="reset" disabled={busy}>取消</button>
      <button type="submit" className="primary" disabled={busy || !chosen || !name.trim()}>创建项目</button>
    </div>
  </form>
}

export function NewWork({ writer, cancel, created, onImport }: {
  writer:Writer; cancel:()=>void; created:()=>void; onImport?:(name:string)=>void
}) {
  const [title,setTitle] = useState('')
  const command = useRef<{name:string; id:string} | undefined>(undefined)
  const busy = !!writer.busy
  function submit(e: FormEvent) {
    e.preventDefault()
    if (busy || !title.trim()) return
    const name = title.trim()
    if (command.current?.name !== name) command.current = { name, id:crypto.randomUUID() }
    void writer.createWork(name, command.current.id, created)
  }
  return <form onSubmit={submit}>
    <label className="form-row"><span>作品名称</span>
      <input autoFocus autoComplete="off" aria-label="作品名称" placeholder="输入作品名称" maxLength={100} value={title}
        disabled={busy} onChange={e => { setTitle(e.target.value); writer.clearError() }}/>
    </label>
    <p className="form-hint">可新建空白正文，也可从 TXT 或 Markdown 文件开始。</p>
    <div className="actions">
      {onImport && <button type="button" className="from-manuscript" disabled={busy}
        onClick={()=>onImport(title)}><Icon name="document"/>从文稿导入</button>}
      <button type="button" disabled={busy} onClick={cancel}>取消</button>
      <button className="primary" disabled={busy || !title.trim()}>创建作品</button>
    </div>
  </form>
}

export function Empty({ create, writer }: {create:()=>void;writer:Writer}) {
  return <main className="empty-project">
    <div className="empty-work">
      <Icon name="book" size={34}/>
      <h1>{writer.project?.title}</h1>
      <p>项目还没有作品。新建第一部作品后，就可以开始写正文。</p>
      <button className="primary" onClick={create}><Icon name="filePlus"/>新建作品</button>
      <small>{writer.project?.path}</small>
    </div>
  </main>
}
