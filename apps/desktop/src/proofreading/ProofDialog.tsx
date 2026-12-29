import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { Dialog } from '../UI'
import { editorText } from '../lineEndings'
import { native, type Work } from '../native'
import type { Writer } from '../useWriter'
import { labels, type Finding, type Passage, type Rule } from './scan'
import { hitKey, nearest, passageText, preview, verifySource, type Session } from './target'
import { useScan } from './useScan'
import './proof.css'

type Props = {
  projectId: string
  work: Work
  chapterId: string
  writer: Writer
  resume?: Session
  onLocate: (session: Session, target: Passage, text: string, note?: string) => void
  onClose: () => void
}

const help = {
  duplicate: '相邻的非空段落去掉首尾空白后完全相同。请核对是否有意重复。',
  punctuation: '句读符号连用。请核对这里的停顿。',
  trailing: '行末有空白。· 表示空格，□ 表示全角空格，⇥ 表示制表符，⍽ 表示不换行空格。',
  invisible: '这里含特殊字符，可能来自复制粘贴。请对照原稿确认是否需要保留。',
  placeholder: '请确认这处写作标记是否还需要补充内容。',
}
const pageSize = 30
function location(hit: Passage, order: Map<string,number>) {
  return '第 '+order.get(hit.chapterId)+' 章 · 第 '+hit.line+' 行 · 第 '+hit.column+' 列'
}

export function ProofDialog({projectId,work,chapterId,writer,resume,onLocate,onClose}: Props) {
  const active = useMemo(() => work.chapters.filter(ch => !ch.archived),[work.chapters])
  const order = useMemo(() => new Map(active.map((ch,i) => [ch.id,i+1])),[active])
  const [scope,setScope] = useState(() => resume && order.has(resume.scope) ? resume.scope : '')
  const [rule,setRule] = useState(resume?.rule)
  const [skipped,skip] = useState<ReadonlySet<string>>(() =>
    resume?.revision === work.revision ? resume.skipped : new Set())
  const [selected,select] = useState<number>()
  const [error,fail] = useState('')
  const list = useRef<HTMLDivElement>(null)
  const inspect = useRef<HTMLElement>(null)
  const documents = writer.project?.manuscriptDocuments?.filter(doc => doc.workId === work.id) ?? []
  const current = documents.findIndex(doc => doc.documentId === work.documentId)
  const title = '《'+work.title+'》'+(documents.length > 1 && current >= 0
    ? ' · 文稿 '+(current+1)+' · '+documents[current].title : '')
  const moving = useRef(false)
  const retryFocus = useRef<HTMLElement | null>(null)
  const {report,error:scanError,retry} = useScan(active,scope,rule)
  const hits = useMemo(() => report?.hits.filter(h => !skipped.has(hitKey(h))) ?? [],[report,skipped])
  const initial = useMemo(() => nearest(hits,order,work.revision,
    resume?.scope === scope && resume.rule === rule ? resume : undefined),[hits,order,work.revision,resume,scope,rule])
  const index = Math.min(selected ?? initial,hits.length-1)
  const hit = hits[index]
  const page = Math.max(0, Math.floor(index / pageSize))
  const start = page*pageSize
  const visible = hits.slice(start, start+pageSize)
  const chapter = hit && active[order.get(hit.chapterId)!-1]
  const text = useMemo(() => chapter ? editorText(chapter.text) : '',[chapter])
  const sample = hit && preview(text,hit)
  const description = hit && (hit.rule === 'pair'
    ? '本章未找到配对的「'+hit.expected+'」，请核对符号和嵌套顺序。' : help[hit.rule])
  const canAnnotate = hit && hit.rule !== 'invisible' && hit.rule !== 'trailing' &&
    hit.end - hit.start <= 160 && !!text.slice(hit.start,hit.end).trim()
  const waiting = !report && !scanError
  const locked = !!writer.busy
  const skippedHere = (report?.hits.length ?? 0) - hits.length
  const status = waiting ? '正在检查…' : scanError ? '检查中断' :
    hits.length+' 处待核对'+(skippedHere ? ' · 略过 '+skippedHere+' 处' : '')

  useLayoutEffect(() => {
    const button = list.current?.querySelector<HTMLElement>('[aria-pressed=true]')
    button?.scrollIntoView({block:'nearest'})
    const box = inspect.current
    const target = box?.querySelector('mark')
    if (box && target) {
      box.scrollTop = 0
      const at = target.getBoundingClientRect().top - box.getBoundingClientRect().top
      if (at > box.clientHeight - 36) box.scrollTop = at - box.clientHeight * 0.3
    }
  },[hit,index])

  useLayoutEffect(() => {
    if (locked || !error || !retryFocus.current) return
    const element = retryFocus.current
    retryFocus.current = null
    // Disabled controls can lose focus while we check the saved manuscript.
    // Do not steal focus from a different control or another dialog.
    if (document.activeElement !== document.body || !list.current?.closest('dialog[open]')) return
    const button = element.isConnected && element.closest('dialog') === list.current.closest('dialog')
      ? element : list.current.querySelector<HTMLElement>('[aria-pressed=true]')
    button?.focus({preventScroll:true})
  },[error,locked])

  function move(to: number, focus = false) {
    if (locked || to < 0 || to >= hits.length) return
    select(to)
    fail('')
    if (focus) requestAnimationFrame(() =>
      list.current?.querySelector<HTMLElement>('[aria-pressed=true]')?.focus({preventScroll:true}))
  }
  function reset() { select(0); fail('') }

  async function locate(target: Passage, note?: string) {
    if (locked || moving.current || !hit || writer.composing.current) return
    const value = passageText(work,target)
    if (value === undefined) {
      fail('这处边界可能位于组合字符内部，未选中文字。请按上方行列信息手动核对。')
      return
    }
    const origin = document.activeElement
    moving.current = true
    fail('')
    // A long duplicate may be an entire chapter. Never arm the next
    // keystroke to replace hundreds of characters in one action.
    const span = target.end-target.start > 160 ? {...target,end:target.start} : target
    const session = {projectId,workId:work.id,documentId:work.documentId,revision:work.revision,
      scope,rule,chapterId:hit.chapterId,start:hit.start,key:hitKey(hit),skipped}
    try {
      const ok = await writer.navigateDocument(async() => {
        const project = await native.refreshProject(projectId)
        if (writer.project?.path !== project.path || !verifySource(projectId,work,project)) throw new Error('文稿已变化。请关闭校对，重新打开项目后再检查。')
        return {project,documentId:work.documentId,chapterId:target.chapterId}
      },() => onLocate(session,span,value,note))
      if (!ok) {
        retryFocus.current = origin instanceof HTMLElement ? origin : null
        fail('未能核对原文位置，请保留现有输入。')
      }
    } finally { moving.current = false }
  }

  return <Dialog title="文稿校对" close={onClose} busy={locked} error={writer.error || error}>
    <section className="proof" aria-label="校对范围与结果" onKeyDown={e => e.stopPropagation()}>
      <div className="proof-toolbar">
        <label>范围<select aria-label="校对范围" data-initial disabled={locked} value={scope}
          onChange={e => {setScope(e.target.value);reset()}}>
          <option value="">全部在写章节（{active.length}）</option>
          {active.map((ch,i) => <option key={ch.id} value={ch.id}>{i+1} · {ch.title}{ch.id===chapterId?'（本章）':''}</option>)}
        </select></label>
        <label>检查<select aria-label="校对类别" disabled={locked} value={rule || ''}
          onChange={e => {setRule(e.target.value as Rule || undefined);reset()}}>
          <option value="">全部类别</option>
          {Object.entries(labels).map(([value,name]) => <option value={value} key={value}>{name}</option>)}
        </select></label>
        <span role="status">{status}</span>
      </div>
      <div className="proof-head">
        <span title={title}>{title}</span>
        <span>只标出疑点，不改动正文</span>
        {!!skipped.size && <button type="button" disabled={locked} onClick={()=>{skip(new Set());reset()}}>恢复全部略过（{skipped.size}）</button>}
      </div>
      {resume && resume.revision !== work.revision && <p className="proof-note">正文有改动，已清除上次略过的记录，按新稿重新检查。</p>}
      {report?.limited && <p role="alert" className="proof-note">仅显示部分结果。疑点超过 2,000 处或成对符号嵌套超过 128 层，请按章或类别复查。</p>}
      {writer.message && <p role="status" className="proof-note">{writer.message}</p>}
      {hit && sample ? <div className="proof-body">
        <div className="proof-results">
          <div ref={list} className="proof-list scroll" role="group" aria-label="校对疑点" onKeyDown={e => {
            if (e.altKey || e.shiftKey || e.ctrlKey || e.metaKey || e.nativeEvent.isComposing || e.keyCode===229) return
            if (e.key==='Enter') { e.preventDefault(); if (!e.repeat) void locate(hit); return }
            const keys: Record<string,number> = {ArrowUp:index-1,ArrowDown:index+1,Home:0,End:hits.length-1,
              PageUp:Math.max(0,index-pageSize),PageDown:Math.min(index+pageSize,hits.length-1)}
            if (Object.hasOwn(keys,e.key)) {e.preventDefault();move(keys[e.key],true)}
          }}>
            {visible.map((item,i) => <button type="button" disabled={locked} key={hitKey(item)}
              aria-pressed={item===hit} tabIndex={item===hit?0:-1} onClick={()=>move(start+i)}>
              <strong>{labels[item.rule]}</strong>
              <span>{location(item,order)}</span>
            </button>)}
          </div>
          {hits.length>pageSize && <nav aria-label="校对分页">
            <button disabled={!page || locked} onClick={()=>move(start-pageSize)}>上一页</button>
            <small>{page+1} / {Math.ceil(hits.length/pageSize)}</small>
            <button disabled={start+pageSize>=hits.length || locked} onClick={()=>move(start+pageSize)}>下一页</button>
          </nav>}
        </div>
        <article ref={inspect} className="proof-inspect scroll" aria-label="核对原文" tabIndex={0}>
          <div className="proof-index">{index+1} / {hits.length}　{location(hit,order)}</div>
          <h3>{chapter.title}</h3>
          <blockquote>{sample.before}<mark>{sample.focus}</mark>{sample.after}</blockquote>
          <strong>{labels[hit.rule]}</strong>
          <p>{description}</p>
          {canAnnotate && <button title="核对正文并填写修改建议，保存后才会写入批注"
            disabled={locked} onClick={()=>void locate(hit,description)}>
            <Icon name="tag" size={14}/>写修改建议</button>}
          {hit.previous && <button disabled={locked} onClick={()=>void locate(hit.previous!)}>
            查看前一处 · {location(hit.previous,order)}</button>}
          {hit.end-hit.start>160 && <p>片段较长，只定位到开头。</p>}
        </article>
      </div> : <div className="proof-empty">
        {scanError ? <><p role="alert">{scanError}</p><button onClick={retry} disabled={locked}>重新检查</button></>
          : waiting ? <p>正在检查 {scope ? 1 : active.length} 章，可以随时关闭。</p> : <>
            <Icon name={report?.limited?'warning':'checkCircle'}/>
            <p>{report?.limited?'当前未列出其他疑点。':skippedHere?'当前范围的疑点均已略过。':'当前范围未发现上述疑点。'}</p>
          </>}
      </div>}
      <div className="proof-actions">
        <button disabled={locked || index<=0} onClick={()=>move(index-1)}>上一处</button>
        <button disabled={locked || index+1>=hits.length} onClick={()=>move(index+1)}>下一处</button>
        <span className="spacer"/>
        {hit && <button disabled={locked} onClick={()=>{skip(new Set(skipped).add(hitKey(hit)));select(index);fail('')}}>略过此处</button>}
        <button disabled={locked} onClick={onClose}>结束校对</button>
        {hit && <button className="primary" disabled={locked} onClick={()=>void locate(hit)}>定位到正文</button>}
      </div>
    </section>
  </Dialog>
}
