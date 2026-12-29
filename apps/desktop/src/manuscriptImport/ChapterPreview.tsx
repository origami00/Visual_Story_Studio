import { useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { chapterPage, partition, planChapters, type ImportChapter, type SplitMode } from './split'
import { useSplitScan } from './splitScan'
import './chapter-preview.css'

interface Props {
  text: string
  format: 'txt' | 'md'
  disabled: boolean
  onChange: (chapters: ImportChapter[] | null) => void
}

const listSize = 30
const levels = ['全部级别','一级 #','二级 ##','三级 ###','四级 ####','五级 #####','六级 ######']

// The import dialog gives each source snapshot a fresh component key. Within
// that snapshot, corrections belong to source offsets, never titles or ranks.
export function ChapterPreview({text,format,disabled,onChange}: Props) {
  const [mode, setMode] = useState<SplitMode>(format === 'md' ? 'markdown' : 'chinese')
  const [level, setLevel] = useState(0)
  const [keep, setKeep] = useState(true)
  const [ignored, ignore] = useState<number[]>([])
  const [names, rename] = useState(new Map<number,string>())
  const [selected, select] = useState<number>()
  const [jump, setJump] = useState('')
  const [badJump, warn] = useState(false)
  const [composing, compose] = useState(false)
  const [leaf, setLeaf] = useState({index:0,tail:false})
  const {headings,error,retry} = useSplitScan(text,mode,level)
  const parts = useMemo(() => headings && partition(text,headings,ignored,keep), [text,headings,ignored,keep])
  const plan = useMemo(() => parts && planChapters(parts,names,keep), [parts,names,keep])
  const last = useMemo(() => {
    const keys = new Set(headings?.map(h => h.start))
    return ignored.filter(key => keys.has(key)).at(-1)
  }, [headings,ignored])

  const valid = composing ? null : plan?.chapters ?? null
  useLayoutEffect(() => { onChange(valid) }, [valid,onChange])

  const rows = plan?.rows ?? []
  const index = Math.max(0,rows.findIndex(row => row.key === selected))
  const item = rows[index]
  const toPreface = index === 0 && item?.key >= 0 && rows.length > 1
  const from = Math.floor(index / listSize) * listSize
  const end = Math.min(rows.length,from+listSize)
  const page = chapterPage(item?.text ?? '',leaf.index)
  const title = useRef<HTMLInputElement>(null)
  const active = useRef<HTMLButtonElement>(null)
  const body = useRef<HTMLPreElement>(null)
  const focus = useRef<'row' | 'name' | 'page' | null>(null)
  const titleHelp = useId()

  useLayoutEffect(() => {
    const view = body.current
    if (view) view.scrollTop = leaf.tail ? view.scrollHeight : 0
  }, [item?.key,keep,leaf])
  useLayoutEffect(() => {
    active.current?.scrollIntoView({block:'nearest'})
  }, [item?.key,index])
  useLayoutEffect(() => {
    if (!disabled && focus.current) {
      const control = focus.current === 'row' ? active.current : focus.current === 'name' ? title.current : body.current
      control?.focus({preventScroll:true})
    }
    focus.current = null
  })

  function show(key?: number, target: typeof focus.current = null) {
    focus.current = target
    select(key)
    setLeaf({index:0,tail:false})
    setJump('')
    warn(false)
  }
  function seek() {
    const value = jump.trim().replace(/[０-９]/gu, c => String(c.charCodeAt(0)-0xff10))
    const n = /^\d{1,4}$/u.test(value) ? Number(value) : 0
    if (n < 1 || n > rows.length) { warn(true); return }
    show(rows[n-1].key,'row')
  }
  function keys(event: KeyboardEvent) {
    if (event.altKey || event.ctrlKey || event.shiftKey || event.metaKey) return
    const to: Record<string,number> = {
      ArrowUp:index-1, ArrowDown:index+1, PageUp:index-listSize,
      PageDown:index+listSize, Home:0, End:rows.length-1,
    }
    if (!Object.hasOwn(to,event.key)) return
    event.preventDefault()
    show(rows[Math.max(0,Math.min(to[event.key],rows.length-1))].key,'row')
  }
  function move(to: number, tail = false) {
    if (!to || to === page.pages-1) focus.current = 'page'
    setLeaf({index:to,tail})
  }
  function join() {
    if (item.key < 0) return
    ignore([...ignored,item.key])
    show(rows[index-1]?.key,'row')
  }
  function undo() {
    if (last === undefined) return
    ignore(ignored.filter(key => key !== last))
    show(last,'row')
  }

  const hint = !plan ? '' : !plan.headings ?
    mode === 'single' ? '整篇保留原文、空白和换行。' :
    headings?.length ? '标题均已并回正文。' : '未识别到独立标题，按整篇一章预览。' :
    keep ? '标题行仍在正文中，改名只影响目录。' :
      '从正文移除 ' + plan.headings + ' 个标题行及其行尾，其他内容原样保留。'
  const issue = badJump ? '请输入 1 至 ' + rows.length + ' 之间的章序。' : plan?.problem
  return <section aria-label="分章预览" className="chapter-preview" inert={disabled} aria-busy={!plan && !error}
    onCompositionStartCapture={() => compose(true)} onCompositionEndCapture={() => compose(false)}
    onKeyDownCapture={event => {
      if (composing || event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) {
        if (event.key === 'Enter' || event.key === 'Escape') event.preventDefault()
        event.stopPropagation()
      }
    }}>
    <div className="cp-settings">
      <label>分章方式<select aria-label="分章方式" value={mode} onChange={e => {
        setMode(e.target.value as SplitMode)
        show()
      }}>
        <option value="single">整篇一章</option>
        <option value="chinese">中文章名</option>
        <option value="markdown">Markdown # 标题</option>
      </select></label>
      {mode === 'markdown' && <select aria-label="标题级别" value={level}
        onChange={e => { setLevel(Number(e.target.value)); show() }}>
        {levels.map((label,i) => <option key={i} value={i}>{label}</option>)}
      </select>}
      {mode !== 'single' && <label><input type="checkbox" checked={keep} onChange={e => {
        setKeep(e.target.checked)
        show(selected)
      }}/>在正文保留标题行</label>}
      {plan && <span role="status">{rows.length} 章</span>}
    </div>

    {!plan || !item ? <div className="cp-state">
      {error ? <><span role="alert">{error}</span>
        {retry && <button type="button" onClick={retry}>重新识别</button>}</> :
        <span role="status">正在识别章节…</span>}
    </div> : <>
      <div className="cp-main">
        <div className="cp-nav">
          <div className="cp-jump">
            <input aria-label="跳转章节" placeholder="输入章序" inputMode="numeric" value={jump}
              aria-invalid={badJump} onChange={e => { setJump(e.target.value); warn(false) }}
              onKeyDown={e => { if (e.key === 'Enter') { e.preventDefault(); e.stopPropagation(); seek() } }}/>
            <button type="button" onClick={seek}>跳转</button>
          </div>
          <div className="cp-list scroll" role="group" aria-label="预览目录" onKeyDown={keys}>
            {rows.slice(from,end).map((row,i) => {
              const current = index === from+i
              const name = row.title || (row.overlong ? '标题过长' : '待命名')
              return <button key={row.key} type="button" aria-pressed={current} tabIndex={current ? 0 : -1}
                ref={current ? active : undefined} aria-label={'第 '+(from+i+1)+' 章 · '+name}
                title={name} onClick={() => show(row.key)}>
                <span>{from+i+1}</span><bdi>{name}</bdi>
                {row.error ? <small>改名</small> : row.empty && <small>{keep ? '仅标题' : '空章'}</small>}
              </button>
            })}
          </div>
          {rows.length > listSize && <div className="cp-paging">
            <button type="button" aria-label="上一页目录" disabled={!from}
              onClick={() => show(rows[from-listSize].key,'row')}>上页</button>
            <small>{from+1}–{end}</small>
            <button type="button" aria-label="下一页目录" disabled={end === rows.length}
              onClick={() => show(rows[end].key,'row')}>下页</button>
          </div>}
        </div>
        <div className="cp-detail">
          <div className="cp-edit">
            <label>章节名称<input ref={title} value={item.input} aria-label="章节名称"
              aria-describedby={titleHelp} aria-invalid={!!item.error} autoComplete="off"
              onChange={e => rename(new Map(names).set(item.key,e.target.value))}
              onKeyDown={e => { if (e.key === 'Enter') { e.preventDefault(); e.stopPropagation(); show(item.key,'row') } }}/></label>
            {item.key >= 0 && <button type="button" onClick={join}
              title={toPreface ? '首个标题留在序言正文中，章数不变' : index ?
                '保留原始标题行，将这一节并入前文' : '保留原始标题行，改为整篇一章'}>并回正文</button>}
            {last !== undefined && <button type="button" onClick={undo}>撤销并回</button>}
          </div>
          <div id={titleHelp} className="cp-meta">
            {item.error ? <span role="alert">{item.error}</span> : <>
              <span>第 {index+1} 章　原稿第 {item.line} 行</span>
              {plan.counts.get(item.title)! > 1 && <span>同名章</span>}
              {item.empty && <span>{keep ? '仅标题' : '空章'}</span>}
              {toPreface && <span>首章并回后转为序言</span>}
            </>}
          </div>
          {/* A text node in <pre> does not render lone CR as a line break.
              Convert for display only, after choosing offsets in the original. */}
          <pre ref={body} className="cp-body scroll" role="region" aria-label="本章正文预览"
            tabIndex={0}>{page.text.replace(/\r\n?/gu,'\n')}</pre>
          <div className="cp-pages" role="group" aria-label="正文翻页">
            <button type="button" onClick={() => move(0)}>开头</button>
            <button type="button" disabled={!page.page} onClick={() => move(page.page-1)}>上一页</button>
            <small>{page.page+1} / {page.pages}</small>
            <button type="button" disabled={page.page+1 === page.pages} onClick={() => move(page.page+1)}>下一页</button>
            <button type="button" onClick={() => move(page.pages-1,true)}>末尾</button>
          </div>
        </div>
      </div>
      <div className="cp-foot">
        {issue ? <>
          <span role="alert">{issue}</span>
          {!badJump && plan.invalid >= 0 && <button type="button"
            onClick={() => show(rows[plan.invalid].key,'name')}>检查名称</button>}
        </> : <>
          <span className={!keep && plan.headings ? 'cp-extract' : undefined}>{hint}</span>
          {!!(plan.empty || plan.duplicates) && <span className="cp-counts">
            {plan.empty > 0 && (keep ? '仅标题 ' : '空章 ') + plan.empty}
            {plan.duplicates > 0 && '　同名章 ' + plan.duplicates}
          </span>}
        </>}
      </div>
    </>}
  </section>
}
