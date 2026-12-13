import { useEffect,useRef,useState } from 'react'
import { resumeReading } from './transfer'
import { editorText } from '../lineEndings'
import { Icon } from '../Icons'
import { explain } from '../native'
import { roles,windowsApi,type Pane,type Target } from './api'
import './workspace.css'

export function AuxiliaryWindow() {
  const [pane,setPane] = useState<Pane>()
  const [error,problem] = useState('')
  const [message,notice] = useState('')
  const [query,search] = useState('')
  const [readingSlot,setBusy] = useState(false)
  const [active,setActive] = useState(false)
  const busy=readingSlot || !active
  const [request,setRequest] = useState('')
  const pending = useRef('')
  const started = useRef(0)
  const loading = useRef(false)
  const alive = useRef(true)
  const invalidated = useRef(false)
  const reading = useRef<HTMLElement>(null)

  useEffect(()=>{
    alive.current=true
    let checking=false
    void load()
    const watch=setInterval(async()=>{
      if (checking || invalidated.current) return
      checking=true
      const id=pending.current
      try {
        const accepted=await windowsApi.status(id || null)
        if (alive.current && id && pending.current===id && (accepted!==null || Date.now()-started.current>15000)) {
          pending.current=''
          setRequest('')
          notice(accepted?'主窗口已定位到该章节。':'主窗口暂未切换。请先完成当前输入或操作。')
        }
      } catch {
        if (alive.current) {
          invalidated.current=true
          setPane(undefined)
          problem('当前项目已关闭，辅助窗口已停止显示。')
        }
      } finally { checking=false }
    },1000)
    return ()=>{alive.current=false;clearInterval(watch)}
  },[])

  useEffect(()=>{if (reading.current) reading.current.scrollTop=0},[pane?.target.documentId,pane?.target.chapterId])

  // Only a committed pane can acknowledge a delivery. A native window
  // being visible says nothing about whether the script or the read worked.
  useEffect(()=>{
    if (!pane || !reading.current || invalidated.current) return
    if (!pane.delivery) {setActive(true);return}
    if(pane.resume){
      try {resumeReading(reading.current,pane.resume,pane.text)}
      catch(cause){problem(explain(cause));return}
    }
    let current=true
    void windowsApi.ready(pane.delivery,pane.target,pane.documentRevision).then(()=>{
      if (current && !invalidated.current) setActive(true)
    },cause=>{
      if (current && !invalidated.current) problem(explain(cause))
    })
    return ()=>{current=false}
  },[pane])

  async function load(target?:Target) {
    if (loading.current || invalidated.current) return
    loading.current=true
    setBusy(true)
    problem('')
    notice('')
    try {
      const view = await (target ? windowsApi.select(target) : windowsApi.read())
      if (alive.current && !invalidated.current) setPane(view)
    } catch (cause) {
      if (alive.current && !invalidated.current) problem(explain(cause))
    } finally {
      loading.current=false
      if (alive.current) setBusy(false)
    }
  }

  async function locate() {
    if (!pane || busy || pending.current || invalidated.current) return
    const id=crypto.randomUUID()
    pending.current=id
    started.current=Date.now()
    setRequest(id)
    notice('正在等待主窗口确认定位。')
    try { await windowsApi.locate(id) }
    catch(cause) {
      pending.current=''
      setRequest('')
      notice('')
      problem(explain(cause))
    }
  }

  function close() { void windowsApi.close().catch(cause=>problem(explain(cause))) }
  const terms=query.trim().toLocaleLowerCase()
  const works=pane?.works ?? []
  const current=works.find(work=>work.documentId===pane?.target.documentId)
  const navigator=pane?.role==='navigator'

  return <div className="studio aux-workspace" data-theme={pane?.light?'light':'dark'}
    onKeyDown={e=>{
      if (e.nativeEvent.isComposing) return
      if (e.code==='F5' || e.ctrlKey && ['KeyR','KeyP','KeyW'].includes(e.code)) e.preventDefault()
    }}>
    <header className="aux-header">
      <Icon name={navigator?'layers':'book'}/>
      <div><h1>{pane?roles[pane.role]:'辅助窗口'}</h1>{pane && <p>{pane.projectTitle}</p>}</div>
      <span className="spacer"/>
      <button className="tool" aria-label="刷新已保存内容" disabled={busy || !pane} onClick={()=>void load()}><Icon name="refresh"/></button>
      <button className="tool" aria-label="关闭辅助窗口" onClick={close}><Icon name="close"/></button>
    </header>
    {pane && <div className={'aux-content' + (navigator?' with-directory':'')}>
      {navigator ? <aside className="aux-directory" aria-label="项目章节目录">
        <input type="search" aria-label="查找作品或章节" placeholder="查找作品或章节" value={query} onChange={e=>search(e.target.value)}/>
        <div className="aux-items scroll">{works.map(work=>{
          const matched=(work.title+' '+work.documentTitle).toLocaleLowerCase().includes(terms)
          const chapters=matched?work.chapters:work.chapters.filter(chapter=>chapter.title.toLocaleLowerCase().includes(terms))
          return chapters.length>0 && <section key={work.documentId}><h2>{work.title} · {work.documentTitle}</h2>{chapters.map(chapter=><button key={chapter.id}
            aria-pressed={work.documentId===pane.target.documentId && chapter.id===pane.target.chapterId}
            disabled={busy} onClick={()=>void load({workId:work.id,documentId:work.documentId,chapterId:chapter.id})}>{chapter.title}</button>)}</section>
        })}</div>
      </aside> :
        <div className="aux-pickers">
          <label>文稿<select value={pane.target.documentId} disabled={busy} onChange={e=>{
            const work=works.find(work=>work.documentId===e.target.value)
            if (work?.chapters[0]) void load({workId:work.id,documentId:work.documentId,chapterId:work.chapters[0].id})
          }}>{works.map(work=><option key={work.documentId} value={work.documentId}>{work.title} · {work.documentTitle}</option>)}</select></label>
          <label>章节<select value={pane.target.chapterId} disabled={busy} onChange={e=>void load({...pane.target,chapterId:e.target.value})}>
            {current?.chapters.map(chapter=><option key={chapter.id} value={chapter.id}>{chapter.title}</option>)}
          </select></label>
        </div>}
      <main className="aux-reading scroll" ref={reading} aria-label="已保存正文">
        <h2>{pane.chapterTitle}</h2><p className="aux-meta">{pane.workTitle} · {pane.documentTitle} · 已保存修订 {pane.documentRevision}</p>
        {pane.text ? <article>{editorText(pane.text)}</article> : <p className="aux-meta">本章还没有正文。</p>}
      </main>
    </div>}
    <footer className="aux-footer">
      {error?<span role="alert">{error}</span>:<span role="status">{busy?(pane && !active?'正在等待窗口切换…':'正在读取…'):message}</span>}
      <button className="primary" disabled={busy || !!request || !pane} onClick={()=>void locate()}>
        <Icon name="chevronRight" size={15}/>在主窗口定位
      </button>
    </footer>
  </div>
}
