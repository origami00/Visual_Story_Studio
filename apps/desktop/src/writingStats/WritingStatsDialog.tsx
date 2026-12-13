import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Icon } from '../Icons'
import type { Work } from '../native'
import type { SaveState } from '../autosave'
import { localDay, type ActivityReader, type Progress } from './activity'
import { buildGoals, deadline, editGoals, goalKey, progress, readGoals, writeGoals, type GoalDraft } from './goals'
import { summarize, type Counts } from './statistics'
import { useActivity, useCalendar } from './useActivity'
import './writing-stats.css'

export interface WritingStatsProps {
  projectId: string
  work: Work
  chapterId: string
  sessionStartRevision: number | null
  readActivity?: ActivityReader
  saving: SaveState['status']
  onGuard: (pending:boolean) => void
  onClose: () => void
}

const format = new Intl.NumberFormat('zh-CN')
function amount(n?: number | null, signed=false) {
  return n == null ? '—' : (signed && n>0 ? '+' : '') + format.format(n)
}

function CountRow({name,data,id}: {name:string;data:Readonly<Counts> | null;id:string}) {
  return <tr><th scope="row">{name}</th>
    <td>{amount(data?.net)}</td><td data-testid={'stats-'+id+'-count'}>{amount(data?.characters)}</td>
    <td>{amount(data?.han)}</td><td>{amount(data?.paragraphs)}</td>
  </tr>
}

function ActivityRow({name,id,data}: {name:string;id:string;data?:Progress|null}) {
  return <tr><th scope="row">{name}</th>
    <td data-testid={'stats-'+id+'-added'}>{amount(data?.inserted)}</td>
    <td>{amount(data?.removed)}</td>
    <td data-testid={'stats-'+id+'-net'} className={data && data.net<0?'ws-negative':'ws-net'}>{amount(data?.net,true)}</td>
    <td>{amount(data?.saves)}</td>
  </tr>
}

function Goal({name,id,value,goal,hint}: {
  name:string; id:string; value:number|null; goal:number|null; hint:string
}) {
  const percent = progress(value,goal)
  return <section className="ws-goal">
    <h3>{name}<span>{percent===null ? '' : percent+'%'}</span></h3>
    <div className="ws-amount">
      <b>{amount(value)}</b>{goal ? ' / '+amount(goal) : ' · 未设目标'}
    </div>
    {percent===null ? <div className="ws-track"/> :
      <progress aria-label={name} data-testid={'stats-'+id+'-progress'} max={100} value={percent}/>}
    <small>{hint}</small>
  </section>
}

// A direct embed is also safe across project changes: the inner component owns
// one preference key, one form and one request scope for its whole lifetime.
export function WritingStatsDialog(props:WritingStatsProps) {
  return <Panel key={JSON.stringify([props.projectId,props.work.id,props.work.documentId])} {...props}/>
}

function Panel({projectId,work,chapterId,sessionStartRevision,readActivity,saving,onGuard,onClose}:WritingStatsProps) {
  const dialog = useRef<HTMLDialogElement>(null)
  const goalButton = useRef<HTMLButtonElement>(null)
  const dailyInput = useRef<HTMLInputElement>(null)
  const guard = useRef(onGuard)
  const composing = useRef(false)
  const refocus = useRef(false)
  const key = goalKey(projectId,work.id)
  const [goals,setGoals] = useState(()=>readGoals(key))
  const [draft,edit] = useState<GoalDraft>()
  const [confirm,ask] = useState<'cancel'|'close'>()
  const [issue,warn] = useState('')
  const [limit,expand] = useState(40)
  const [saved,notify] = useState(false)
  const today = useCalendar()
  const query = useMemo(()=>({projectId,workId:work.id,documentId:work.documentId,
    expectedRevision:work.revision,sessionStartRevision,...localDay(today)}),
    [projectId,work.id,work.documentId,work.revision,sessionStartRevision,today])
  const {data,error,loading,reload} = useActivity(query,readActivity)
  const {current,total,chapters} = useMemo(()=>summarize(work,chapterId),[work,chapterId])
  const day = data?.day?.net ?? null
  const due = deadline(goals,total.characters,today)
  const remaining = (goals.total ?? 0)-total.characters
  const dailyHint = day===null ? (loading?'正在核对今日保存记录':'今日记录不可用') : !goals.daily ? '按已保存的非空白字符计算' :
    day>=goals.daily ? '今日目标已达成' : '还差 '+amount(goals.daily-day)+' 个字符'
  const totalHint = !goals.total ? '全部未归档章节' : remaining<=0 ? '全书目标已达成' :
    !due ? '还差 '+amount(remaining)+' 个字符' :
    due.days===0 ? '已过截止日 '+goals.due+'，还差 '+amount(remaining) :
    '截至 '+goals.due+'，含今天共 '+due.days+' 天，每天需净增 '+amount(due.pace)
  const dirty = draft && JSON.stringify(draft)!==JSON.stringify(editGoals(goals))
  const title = chapters.find(c=>c.id===chapterId)?.title

  useLayoutEffect(()=>{guard.current=onGuard},[onGuard])
  useLayoutEffect(()=>{
    const el=dialog.current!
    // Some WebView close requests cannot be cancelled after native date
    // edits. Route Escape through the dirty-form guard before default close.
    el.setAttribute('closedby','none')
    el.showModal()
    return ()=>{guard.current(false);el.close()}
  },[])
  useLayoutEffect(()=>{guard.current(!!dirty)},[dirty])
  useLayoutEffect(()=>{
    if (draft && !confirm) dailyInput.current?.focus()
    if (!draft && refocus.current) {
      goalButton.current?.focus({preventScroll:true})
      refocus.current=false
    }
  },[!!draft,confirm])

  function end() {
    warn('')
    edit(undefined)
    ask(undefined)
    refocus.current=true
  }
  function close(mode:'cancel'|'close') {
    if (composing.current) return
    if (confirm) { ask(undefined); return }
    if (dirty) { ask(mode); return }
    if (mode==='close') onClose()
    else end()
  }
  function save() {
    if (!draft || composing.current || confirm) return
    try {
      const next=buildGoals(draft)
      writeGoals(key,next)
      setGoals(next)
      notify(true)
      end()
    } catch (e) { warn(e instanceof Error?e.message:'未能保存目标。') }
  }

  return <dialog ref={dialog} className="ws-dialog" aria-label="写作统计"
    onCancel={e=>{e.preventDefault();close(draft?'cancel':'close')}}
    onKeyDownCapture={e=>{
      if (e.key!=='Escape') return
      e.preventDefault()
      e.stopPropagation()
      if (!e.repeat && !e.nativeEvent.isComposing && e.nativeEvent.keyCode!==229) close(draft?'cancel':'close')
    }}
    onKeyDown={e=>e.stopPropagation()}>
    <div className="ws-title">
      <Icon name="book"/><h2>写作统计</h2><span title={work.title}>{work.title}</span>
      <button aria-label="关闭写作统计" className="tool" onClick={()=>close('close')}><Icon name="close"/></button>
    </div>
    <div className="ws-content scroll">
      <div className="ws-section">
        <div className="ws-line"><h3>写作目标</h3><time dateTime={today}>{today}</time>
          <span role="status">{saved && !draft?'目标已保存':''}</span>
          <button ref={goalButton} disabled={!!draft} onClick={()=>{notify(false);edit(editGoals(goals))}}>
            <Icon name="settings" size={14}/>设置目标</button>
        </div>
        {draft ? <form className="ws-form" onSubmit={e=>{e.preventDefault();save()}}
          onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}>
          <div className="ws-fields">
            <label>每日净增目标<input ref={dailyInput} value={draft.daily} inputMode="numeric" readOnly={!!confirm}
              placeholder="字符数" onChange={e=>edit({...draft,daily:e.target.value})}/></label>
            <label>全书目标<input value={draft.total} inputMode="numeric" readOnly={!!confirm}
              placeholder="字符数" onChange={e=>edit({...draft,total:e.target.value})}/></label>
            <label>截止日期<input type="date" value={draft.due} readOnly={!!confirm}
              onChange={e=>edit({...draft,due:e.target.value})}/></label>
          </div>
          {issue && <p role="alert">{issue}</p>}
          {confirm ? <div className="ws-line">
            <strong>放弃未保存的目标？</strong>
            <button type="button" onClick={()=>ask(undefined)}>继续编辑</button>
            <button type="button" onClick={()=>{end();if(confirm==='close') onClose()}}>放弃修改</button>
          </div> : <div className="ws-line">
            <span>只保存在本机当前作品的偏好中。留空可清除。</span>
            <button type="button" onClick={()=>close('cancel')}>取消</button>
            <button type="submit" className="ws-primary">保存目标</button>
          </div>}
        </form> : <div className="ws-goals">
          <Goal name="今日净增" id="daily" value={day} goal={goals.daily} hint={dailyHint}/>
          <Goal name="全书非空白字符" id="total" value={total.characters} goal={goals.total} hint={totalHint}/>
        </div>}
      </div>
      <section className="ws-section">
        <div className="ws-line"><h3>文稿存量</h3>
          <span className="ws-current" title={title}>{title}</span>
          <small>{saving==='clean' ? '已保存' : '含尚未保存的输入'}</small>
        </div>
        <table aria-label="文稿存量">
          <thead><tr><th>范围</th><th>净字数</th><th>非空白字符</th><th>汉字</th><th>段落</th></tr></thead>
          <tbody>
            <CountRow id="chapter" name="当前章" data={current}/>
            <CountRow id="work" name={'全书 · '+chapters.length+' 章'} data={total}/>
          </tbody>
        </table>
        <p className="ws-help">净字数统计各语种字母、汉字和数字。非空白字符另计标点与符号。全书不含归档章。</p>
      </section>
      <section className="ws-section">
        <div className="ws-line"><h3>写作记录</h3>
          <span>{loading?'正在核对…':'已保存的非空白字符'}</span>
          {readActivity && <button disabled={loading} onClick={reload}>刷新统计</button>}
        </div>
        <table aria-label="写作记录">
          <thead><tr><th>时段</th><th>新增</th><th>删减</th><th>净增</th><th>保存次数</th></tr></thead>
          <tbody>
            <ActivityRow name="今天" id="day" data={data?.day}/>
            <ActivityRow name="本次打开" id="session" data={data?.session}/>
          </tbody>
        </table>
        {error && <p role="alert">{error}</p>}
        {!loading && !error && (!data?.day || !data?.session) &&
          <p className="ws-help">“—” 表示记录不完整或尚未接入，无法核实该时段。</p>}
        <p className="ws-help">新增和删减按保存记录中的文本变更统计。批量替换、恢复和章节调整不计入写作量。</p>
      </section>
      <details className="ws-section ws-chapters">
        <summary>章节明细 · {chapters.length} 章</summary>
        <table aria-label="章节明细">
          <thead><tr><th>章节</th><th>净字数</th><th>非空白字符</th><th>汉字</th><th>段落</th></tr></thead>
          <tbody>{chapters.slice(0,limit).map((ch,index)=>
            <CountRow key={ch.id} name={index+1+' · '+ch.title} data={ch.counts} id={'item-'+index}/>)}</tbody>
        </table>
        {chapters.length>limit && <button onClick={()=>expand(n=>n+40)}>显示更多章节</button>}
      </details>
    </div>
  </dialog>
}
