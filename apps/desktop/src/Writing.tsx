import { useContext, useEffect, useMemo, useState } from 'react'
import { deferredPanel } from './deferredDialog'
import { useReaderEdit, type ReaderEdit } from './useReaderEdit'
import { ProseStyle, proseVariables, useProseStyle } from './ProseStylePanel'
import type { ProsePreferences } from './proseStyle'
import {useLinkedViews,SessionManuscript} from './linkedViews/useLinkedViews'
import {LinkedPane} from './linkedViews/LinkedPane'
import { editorText } from './lineEndings'
import { FindBar } from './FindBar'
import { Icon } from './Icons'
import { Desk, EditorActivation, type Pane, type HistoryControl } from './Desk'
import { HistoryPane } from './HistoryPane'
import { explain, type ChapterDialogKind, type Project, type Work } from './native'
import { chapterCount, stamp, type Preferences } from './settings'
import { ChapterList } from './ChapterList'
import './chapter-writing.css'
import type { Writer } from './useWriter'
import { resumePosition,type ReadingTransfer } from './workspaceWindows/transfer'
import { windowsApi, type Spec } from './workspaceWindows/api'

const ContinuousReader = deferredPanel(() => import('./ContinuousReader').then(m => m.ContinuousReader),
  (props, failed) => <div className="continuous-reader">
    {failed ? <p className="reader-problem" role="alert">阅读区未能加载。{props.slot === 'reference'
      ? '请关闭这个对照视图，保存正文后再试。' : '请点「返回写作」，保存正文后再试。'}</p>
      : <p role="status">正在打开阅读区…</p>}
  </div>)

export const saveLabels = { clean: '已保存', dirty: '未保存', saving: '保存中', error: '保存失败' }

type Props = {
  writer: Writer
  history: HistoryControl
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
  onAnnotations: () => void
  onLineJump: (area: HTMLTextAreaElement | null) => void
  chapterAction: (kind:ChapterDialogKind,id:string)=>void
  visitChapter:(id:string)=>void
  moveChapter:(id:string,index:number)=>void
}

function total(work:Work) {
  return work.chapters.reduce((sum,c)=>c.archived ? sum : sum+chapterCount(c).characters,0)
}
function Stats({writer, prefs, set, prose, setProse}: Pick<Props,'writer'|'prefs'|'set'> & {prose:ProsePreferences; setProse:(style:ProsePreferences)=>void}) {
  const work = writer.work!
  const item = writer.chapter!
  const numbers = chapterCount(item)
  const saved = writer.saving.status === 'clean'
  return <div className="property-scroll scroll pane-fill">
    <details open>
      <summary><Icon name="down" size={13}/>文稿信息</summary>
      <dl className="details">
        <div><dt>作品</dt><dd>{work.title}</dd></div>
        <div><dt>全书</dt><dd>{work.chapters.filter(c=>!c.archived).length} 章 · {total(work).toLocaleString('zh-CN')} 字符</dd></div>
        <div><dt>本章</dt><dd>{item.title}</dd></div>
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
        <label className="check" title="仅在本机记住此项目的光标和滚动位置。关闭后清除已记位置。">
          <input type="checkbox" checked={writer.resumeEnabled} disabled={!!writer.busy} onChange={e=>writer.setResume(e.target.checked)}/>
          重开项目时回到停笔处
        </label>
      </div>
    </details>
    <ProseStyle style={prose} onChange={setProse}/>
    <button className="subtle export" onClick={()=>void writer.exportDraft()}><Icon name="download" size={15}/>另存本章副本</button>
  </div>
}
function Reference({project, initial, style, transfer, onEdit}: {
  onEdit: ReaderEdit
  project:Project;initial:string;style:ProsePreferences;transfer:(work:Work)=>ReadingTransfer
}) {
  const {works, manuscriptDocuments} = project
  const titles = new Map(manuscriptDocuments?.map(doc => [doc.documentId, doc.title]))
  const counts = new Map<string, number>()
  for (const work of works) counts.set(work.title, (counts.get(work.title) ?? 0) + 1)
  const [selected, select] = useState(initial)
  const item = works.find(w => w.documentId === selected) ?? works.find(w=>w.chapters.some(c=>c.id===initial)) ?? works[0]
  const chapter = item.chapters.find(c=>c.id===initial && !c.archived) ?? item.chapters.find(c=>!c.archived)
  return <div className="reference pane-fill">
    <select aria-label="对照作品" value={item.documentId} onChange={e=>select(e.target.value)}>
      {works.map((w,i)=><option key={w.documentId} value={w.documentId}>
        {counts.get(w.title) === 1 ? w.title : (i+1) + ' · ' + w.title + ' · ' + (titles.get(w.documentId) || '文稿')}
      </option>)}
    </select>
    <ContinuousReader key={item.documentId} projectId={project.id} work={item} currentId={chapter?.id ?? ''} style={style} slot="reference" onTransfer={transfer(item)} onEdit={onEdit}/>
  </div>
}
export function Writing(props:Props) {
  const { writer, prefs, set, create, focus, blocked, reset, find, search, onFocus, choose } = props
  const work = writer.work!
  const project = writer.project!
  const manuscript = project.manuscriptDocuments?.find(doc => doc.workId === work.id && doc.documentId === work.documentId)
  const [prose, setProse] = useProseStyle()
  const linkedViews=useLinkedViews(writer)
  const [reading, read] = useState(false)
  const editReading = useReaderEdit(writer, linkedViews.primary, blocked, () => {
    read(false)
    search(false)
  })
  const activation = useContext(EditorActivation)
  useEffect(() => { read(false) }, [activation, find])
  const [cursor,position] = useState({line:1,column:1,selected:0})
  const chapter = writer.chapter!
  const active = work.chapters.filter(c=>!c.archived)
  const index = active.findIndex(c=>c.id===chapter.id)
  const amount = chapterCount(chapter).characters
  const inputText = useMemo(()=>editorText(chapter.text),[chapter.text])
  async function restoreTaskWindows(slots: Spec[]) {
    let reason: unknown
    const restored = await writer.openAuxiliary(async () => {
      try {
        await windowsApi.open(project.id, slots, true, prefs.light)
      } catch (error) {
        reason = error
        throw error
      }
    })
    if (!restored) throw new Error(reason ? explain(reason) : '无法切换辅助窗口。请确认正文已保存后重试。')
  }
  function transfer(item:Work,retire?:()=>boolean):ReadingTransfer {
    return async(mark,move)=>{
      if(writer.busy||writer.composing.current||blocked||(move&&!retire))return
      const source=item.chapters.find(c=>c.id===mark.id&&!c.archived)
      if(!source){writer.fail('对照章节已变化，请重新选择。');return}
      const target={workId:item.id,documentId:item.documentId,chapterId:source.id}
      const opened=await writer.openAuxiliary(async()=>{
        const resume=await resumePosition(target,source.text,mark)
        await windowsApi.open(project.id,[{role:'reference',target}],false,prefs.light,resume)
      })
      if(!opened)return
      if(move&&!retire?.())writer.notice('已另开此章。布局已改变，当前区域保持不变。')
    }
  }
  function render(kind:Pane, id:string, tools:boolean, openName = 0,retireReference?:()=>boolean) {
    if (tools) {
      if (kind==='tree') return <button className="tool" title="新建作品   Ctrl+N" aria-label="添加作品" onClick={create}><Icon name="plus"/></button>
      if (kind==='properties') return <button className="tool" title="切换主题" aria-label="切换主题" onClick={()=>set({light:!prefs.light})}>
        <Icon name={prefs.light?'moon':'sun'} size={15}/></button>
      if (kind==='preview') return <><button type="button" className="linked-toggle" aria-pressed={linkedViews.linked.has(id)} disabled={!!writer.busy||linkedViews.composing} onClick={()=>linkedViews.toggle(id)}>{linkedViews.linked.has(id)?'返回对照阅读':'联动编辑当前章节'}</button>{linkedViews.linked.has(id)&&<button className="tool" aria-label={focus?'退出专注':'专注当前视图'} onClick={()=>{if(linkedViews.session.focusPane(id))onFocus()}}><Icon name={focus?'unfocus':'focus'} size={15}/></button>}</>
      if (kind==='history') return <><small>只读预览</small>
        <button className="tool" aria-label="切换主题" title="切换主题" onClick={()=>set({light:!prefs.light})}>
          <Icon name={prefs.light?'moon':'sun'} size={15}/></button></>
      return <>
        <label className="work-select">
          <span>{work.title}</span><Icon name="down" size={12}/>
          <select aria-label="当前作品" value={work.documentId} onChange={e=>choose(e.target.value)}>
            {project.works.map(w=><option key={w.documentId} value={w.documentId}>{w.title}</option>)}
          </select>
        </label>
        <span className="spacer"/>
        <button className="tool" aria-label={reading?'返回写作':'阅读作品'} aria-pressed={reading} onClick={()=>{
          if (writer.composing.current || writer.busy) return
          if (!reading) {
            void writer.enterOverview(() => read(true))
          } else {
            read(false)
            requestAnimationFrame(()=>writer.field.current?.focus({ preventScroll: true }))
          }
        }}><Icon name={reading?'pen':'book'} size={15}/></button>
        <button className="tool" aria-label="书签与批注" title="标记当前正文选区或段落" disabled={reading}
          onClick={props.onAnnotations}><Icon name="tag" size={15}/></button>
        <button className="tool" aria-label="从光标拆分" title="从光标拆分章节　Ctrl+Shift+Enter"
          onClick={()=>props.chapterAction('split',chapter.id)}><Icon name="splitY" size={15}/></button>
        <button className="tool" aria-label="在正文中查找" title="查找正文   Ctrl+F" aria-pressed={find} onClick={()=>search(!find)}><Icon name="search" size={14}/></button>
        <button className="tool" aria-label={focus?'退出专注':'专注写作'} title="切换专注   Alt+Shift+F" onClick={onFocus}>
          <Icon name={focus?'unfocus':'focus'} size={15}/></button>
      </>
    }
    if (kind==='tree') return <ChapterList work={work} works={project.works} currentId={chapter.id}
      disabled={!!writer.busy} modified={writer.saving.status!=='clean'} onSelect={props.visitChapter}
      onAction={props.chapterAction} onMove={props.moveChapter} onSwitchWork={choose} onNewWork={create}/>
    if (kind==='properties') return <Stats writer={writer} prefs={prefs} set={set} prose={prose} setProse={setProse}/>
    if (kind==='preview') return <LinkedPane key={id} pane={id} linked={linkedViews.linked.has(id)} session={linkedViews.session} source={linkedViews.source} workTitle={work.title} title={chapter.title} fontSize={prefs.font} style={prose} onLineJump={props.onLineJump} findBar={find&&linkedViews.activePane===id?<FindBar docId={chapter.id} field={writer.field} value={inputText} onClose={()=>search(false)}/>:undefined}><Reference project={project} initial={chapter.id} style={prose} transfer={item=>transfer(item,retireReference)} onEdit={editReading}/></LinkedPane>
    if (kind==='history') return <HistoryPane projectId={project.id} works={project.works}
      work={work} chapter={chapter} text={chapter.text} busy={!!writer.busy}
      refresh={writer.historyRefresh} openName={openName} onName={writer.nameVersion}
      onRestore={writer.restoreVersion} onStar={writer.starVersion} onDialog={writer.markHistoryDialog}/>
    return <div className="paper pane-fill prose-styled" style={proseVariables(prose)}>
      {reading && <ContinuousReader projectId={project.id} work={work} currentId={chapter.id} style={prose} onTransfer={transfer(work)} onEdit={editReading}/>}
      <div className="writing-manuscript pane-fill" hidden={reading}>
      {find && linkedViews.activePane==='script' && <FindBar docId={chapter.id} field={writer.field} value={inputText} onClose={()=>search(false)}/>}
      <div className="manuscript-head">
        <div className="work-path"><Icon name="book" size={14}/><span>{work.title}</span><Icon name="right" size={12}/>
          {manuscript && <>
            <span className="manuscript-title" title={manuscript.title} key={manuscript.documentId}
              data-entity-kind="document" data-entity-id={manuscript.documentId} data-search-field="title">
              {manuscript.title}
            </span>
            <Icon name="right" size={12}/>
          </>}
          <span className="chapter-index">{index+1} / {active.length} 章</span>
          <div className="page-switch">
            <button className="tool" aria-label="上一章" title="上一章　Alt+PageUp" disabled={index<=0} onClick={()=>props.visitChapter(active[index-1].id)}><Icon name="chevronLeft" size={14}/></button>
            <button className="tool" aria-label="下一章" title="下一章　Alt+PageDown" disabled={index>=active.length-1} onClick={()=>props.visitChapter(active[index+1].id)}><Icon name="chevronRight" size={14}/></button>
          </div>
        </div>
        <div className="chapter-heading">
          <h1 key={chapter.id} title={chapter.title} data-entity-kind="chapter" data-entity-id={chapter.id}
            data-search-field="title">{chapter.title}</h1>
          <button className="tool" aria-label="重命名本章" title="重命名本章　F2" onClick={()=>props.chapterAction('rename',chapter.id)}><Icon name="pencil" size={14}/></button>
        </div>
      </div>
      <SessionManuscript pane="script" session={linkedViews.session} source={linkedViews.source} field={linkedViews.primary} fontSize={prefs.font} onCursor={position} layoutKey={JSON.stringify(prose)}/>
      {writer.saving.status==='error' && <div className="save-alert" role="alert">
        <Icon name="warning"/><span>{explain(writer.saving.error)}</span>
        <button onClick={()=>void writer.saveNow()}>重试</button>
        <button onClick={()=>void writer.exportDraft()}>另存副本</button>
      </div>}
      {prefs.stats && !focus && <div className="writing-foot">
        <span>{amount.toLocaleString('zh-CN')} 字符</span>
        {cursor.selected>0 && <span>已选 {cursor.selected}</span>}
        <span className="spacer"/>
        <button className="jump-position" title="转到行列　Ctrl+G" onClick={() => props.onLineJump(linkedViews.primary.current)}>
          行 {cursor.line}　列 {cursor.column}
        </button>
      </div>}
      </div>
    </div>
  }
  return <Desk focus={focus} blocked={blocked||linkedViews.composing} editorPaneId={linkedViews.activePane} resetKey={reset} render={render} history={props.history} onDialog={writer.markHistoryDialog}
    taskWindows={{ projectId: project.id, documentId: work.documentId, capture: () => windowsApi.list(project.id), restore: restoreTaskWindows }}/>
}
