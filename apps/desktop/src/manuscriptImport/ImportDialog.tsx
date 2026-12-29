import { invoke } from '@tauri-apps/api/core'
import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { trimChapterTitle } from '../chapterLabels'
import { Icon } from '../Icons'
import { explain, type Project } from '../native'
import { Dialog } from '../UI'
import type { Writer } from '../useWriter'
import { ChapterPreview } from './ChapterPreview'
import { SourcePanel, size } from './SourcePanel'
import { checkedSource, inspectChapters, workNameError,
  type Format, type Part, type Snapshot } from './model'
import { riskLabel, searchRisks, type Risks } from './longReview'
import { sourceError } from './split'
import { useImport } from './useImport'
import './import-dialog.css'

interface Props {
  writer: Writer
  project: Project
  initialName: string
  closeRequest: number
  onClose: () => void
  onImported: (count:number) => void
}
type Confirmation = ReturnType<typeof inspectChapters> & { name:string; risks:Risks }
type Prompt = {kind:'discard'} | {kind:'replace'; source:Snapshot} |
  {kind:'original'} | {kind:'confirm'; review:Confirmation}

export function ImportDialog({writer,project,initialName,closeRequest,onClose,onImported}: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const composing = useRef(false)
  const choosing = useRef(false)
  const [text, setText] = useState('')
  const [format, setFormat] = useState<Format>('txt')
  const [snapshot, setSnapshot] = useState<Snapshot & {sequence:number}>()
  const [reviewing, review] = useState(false)
  const [chapters, setChapters] = useState<Part[] | null>(null)
  const [name, setName] = useState(initialName)
  const customName = useRef(!!initialName.trim())
  const [reading, setReading] = useState(false)
  const [prompt, ask] = useState<Prompt>()
  const [issue, warn] = useState('')
  const {pending,sending,send} = useImport(writer,project,onImported)
  const busy = !!writer.busy || reading
  const locked = busy || !!pending
  const titleIssue = workNameError(name,project.works)
  const inputIssue = useMemo(() => text ? sourceError(text) : '',[text])
  const error = issue || writer.error || (!reviewing ? inputIssue : name && titleIssue)

  useLayoutEffect(() => {
    const el = dialog.current!
    el.showModal()
    return () => el.close()
  }, [])
  useLayoutEffect(() => {
    const selector = reviewing ? '[aria-label="作品名称"]' : '[data-picker]'
    dialog.current?.querySelector<HTMLElement>(selector)?.focus()
  },[reviewing])
  function clear() {
    warn('')
    writer.clearError()
  }
  function canAct() {
    return !busy && !sending.current && !choosing.current && !composing.current
  }
  function cancel() {
    if (!canAct() || prompt) return
    if (text || snapshot) ask({kind:'discard'})
    else onClose()
  }
  // A window close cannot bypass either the confirmation or an in-flight
  // write. Close during a native picker never closes the writing window.
  useLayoutEffect(() => { if (closeRequest) cancel() },[closeRequest])

  function showPreview(source: Snapshot) {
    clear()
    ask(undefined)
    setChapters(null)
    setSnapshot(previous=>({...source,sequence:(previous?.sequence ?? 0)+1}))
    if (!customName.current) setName(source.fileName?.replace(/\.[^.]+$/u,'') ?? '')
    review(true)
  }
  function prepare(source: Snapshot) {
    if (!snapshot) return showPreview(source)
    if (source === snapshot || (!source.fileName && !snapshot.fileName &&
        source.format === snapshot.format && source.text === snapshot.text)) {
      clear()
      review(true)
    } else ask({kind:'replace',source})
  }
  async function choose() {
    if (!canAct() || pending) return
    choosing.current = true
    setReading(true)
    clear()
    try {
      const result = await invoke<unknown>('choose_manuscript_source',{projectId:project.id})
      if (result !== null) prepare(checkedSource(result))
    } catch (e) {
      warn(explain(e))
    } finally {
      setReading(false)
      choosing.current = false
    }
  }
  function previewPaste() {
    if (!canAct() || !text || inputIssue || pending) return
    prepare({format,text,bytes:new TextEncoder().encode(text).length})
  }
  function confirm() {
    if (!canAct() || !chapters || titleIssue || pending) return
    clear()
    try {
      const result = inspectChapters(chapters)
      ask({kind:'confirm',review:{...result,name:trimChapterTitle(name),risks:searchRisks(result.parts)}})
    } catch (e) { warn(explain(e)) }
  }
  function commit(plan: Confirmation) {
    if (!canAct() || pending) return
    ask(undefined)
    void send({name:plan.name,chapters:plan.parts,commandId:crypto.randomUUID()})
  }
  const back = () => ask(undefined)
  const original = snapshot?.fileName ?? '粘贴正文'
  const unusedPaste = !!text && !!snapshot && (!!snapshot.fileName || snapshot.text !== text)

  return <>
    <dialog ref={dialog} className="modal manuscript-import" aria-label="导入文稿" data-review={reviewing}
      onCancel={e=>{e.preventDefault();cancel()}}
      onCompositionStartCapture={()=>{composing.current=true}}
      onCompositionEndCapture={()=>{composing.current=false}}
      onKeyDownCapture={e=>{
        if (composing.current || e.nativeEvent.isComposing || e.nativeEvent.keyCode===229) {
          if (e.key==='Enter' || e.key==='Escape') e.preventDefault()
          e.stopPropagation()
        }
      }}>
      <div className="modal-title">
        <h2>导入文稿</h2><span title={project.title}>{project.title}</span>
        <button className="tool" aria-label="关闭导入文稿" onClick={cancel} disabled={busy}><Icon name="close"/></button>
      </div>
      <div className="mi-main">
        <div className="mi-progress">
          <span aria-current={!reviewing ? 'step' : undefined}><b>1</b>选择稿件</span>
          <span aria-current={reviewing ? 'step' : undefined}><b>2</b>分章核对</span>
          {reviewing && snapshot && <small title={original}><bdi>{original}</bdi>
            {snapshot.encoding && ' · ' + snapshot.encoding} · {size(snapshot.bytes)}</small>}
        </div>
        {!reviewing && <SourcePanel text={text} format={format} reading={reading} choose={choose} warn={warn}
          change={next=>{clear();setText(next)}} setFormat={setFormat}/>}
        {snapshot && <div className="mi-review" hidden={!reviewing}>
          <label className="mi-title">作品名称
            <input autoComplete="off" aria-label="作品名称" value={name} disabled={locked}
              aria-invalid={!!name && !!titleIssue} placeholder="为新作品命名"
              onChange={e=>{clear();customName.current=true;setName(e.target.value)}}/>
          </label>
          <ChapterPreview key={snapshot.sequence} text={snapshot.text} format={snapshot.format}
            onChange={setChapters} disabled={locked || !reviewing}/>
        </div>}
        {error && <p role="alert" className="mi-problem">{error}</p>}
      </div>
      <div className="mi-footer actions">
        {reviewing && !pending && <button disabled={busy} onClick={()=>{if(canAct()){clear();review(false)}}}>返回选稿</button>}
        {reviewing && <button disabled={busy} onClick={()=>{if(canAct())ask({kind:'original'})}}>查看原稿</button>}
        {!reviewing && snapshot && <button disabled={busy} onClick={()=>{if(canAct())prepare(snapshot)}}>继续核对</button>}
        <span className="spacer"/>
        {writer.busy && <span role="status">{writer.busy}…</span>}
        <button disabled={busy} onClick={cancel}>取消</button>
        {!reviewing ? <button className="primary" disabled={busy || !text || !!inputIssue} onClick={previewPaste}>预览分章</button>
          : pending ? <button className="primary" disabled={busy} onClick={()=>void send(pending)}>重试原导入</button>
          : <button className="primary" disabled={busy || !chapters || !!titleIssue} onClick={confirm}>导入为新作品</button>}
      </div>
    </dialog>
    {prompt?.kind==='discard' && <Dialog title="放弃导入" close={back} busy={false}>
      <p>{pending ? '作品可能已保存。关闭后将无法重试原导入，请重开项目并在总览核对，避免重复创建。'
        : '将关闭本次预览并清除粘贴内容和分章调整。项目和原文件均不会修改。'}</p>
      <div className="actions">
        <button data-initial onClick={back}>继续导入</button>
        <button className="danger" onClick={onClose}>{pending ? '关闭并稍后核对' : '放弃导入'}</button>
      </div>
    </Dialog>}
    {prompt?.kind==='replace' && <Dialog title="更换稿件" close={back} busy={false}>
      <p>开始新预览将清除上一份预览的分章调整和章名，原文件保持不变。</p>
      <div className="actions">
        <button data-initial onClick={back}>保留原预览</button>
        <button className="primary" onClick={()=>showPreview(prompt.source)}>更换稿件</button>
      </div>
    </Dialog>}
    {prompt?.kind==='original' && snapshot && <Dialog title="查看原稿" close={back} busy={false}>
      <p>以下是分章前的完整内容，可全选复制。</p>
      <textarea data-initial className="mi-original scroll" aria-label="原稿全文" readOnly value={snapshot.text}/>
      <div className="actions"><button onClick={back}>返回核对</button></div>
    </Dialog>}
    {prompt?.kind==='confirm' && <ConfirmationDialog plan={prompt.review} project={project.title} unusedPaste={unusedPaste}
      submit={()=>commit(prompt.review)} close={back}/>}
  </>
}

function ConfirmationDialog({plan,project,unusedPaste,submit,close}: {
  plan:Confirmation; project:string; unusedPaste:boolean; submit:()=>void; close:()=>void
}) {
  return <Dialog title="确认导入" close={close} busy={false}>
    <div className="mi-confirm">
      <p>将在「<bdi>{project}</bdi>」中创建新作品，现有作品和原文件保持不变。</p>
      <div><strong>《<bdi>{plan.name}</bdi>》</strong>
        <span>{plan.parts.length} 章 · 正文 {size(plan.bytes)}（UTF-8）</span>
      </div>
      {plan.repeated > 0 && <p>有 {plan.repeated} 章与其他章节同名，将按预览顺序分别保存。</p>}
      {plan.empty > 0 && <p>有 {plan.empty} 个空章，将保留在目录中。</p>}
      {plan.risks.length > 0 && <p className="mi-warning">{riskLabel(plan.risks)}可返回核对，选择「拆分长章」，或保留原章并在正文中用 Ctrl+F 查找。</p>}
      {unusedPaste && <p className="mi-warning">粘贴区还有其他内容，本次仅导入预览中的文稿，其余内容将随窗口关闭。</p>}
    </div>
    <div className="actions">
      <button data-initial onClick={close}>返回核对</button>
      <button className="primary" onClick={submit}>确认导入</button>
    </div>
  </Dialog>
}
