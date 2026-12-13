import {useEffect,useLayoutEffect,useRef,useState} from 'react'
import {invoke} from '@tauri-apps/api/core'
import {explain} from '../native'
import './workRelations.css'

type Work={id:string;title:string;archived:boolean;revision:number}
type Fields={relationType:string;description:string}
type Link=Fields & {id:string;source:string;target:string;revision:number;updatedAt:number;retired:boolean}
type Directory={projectId:string;snapshot:string;works:Work[];links:Link[]}
type Edit={kind:'create';source:string;target:string;fields:Fields}|
  {kind:'update';id:string;fields:Fields}|{kind:'retire'|'restore';id:string}
type Draft=Fields & {kind:Edit['kind'];id?:string;source:string;target:string}
type Request={projectId:string;documentId:string;commandId:string;expectedSnapshot:string;edit:Edit}
type Receipt={directory:Directory;id:string;replayed:boolean}
type Props={
  projectId:string;documentId:string;workId:string
  onClose:()=>void;onDirtyChange:(value:boolean)=>void
  onOpen?:(workId:string,confirm:()=>Promise<boolean>)=>Promise<void>
  available:string[]
}

function encode(d:Draft):Edit{
  const fields={relationType:d.relationType.trim(),description:d.description}
  if(d.kind==='create')return {kind:d.kind,source:d.source,target:d.target,fields}
  if(!d.id)throw new Error('WORK_RELATION_INVALID')
  return d.kind==='update'?{kind:d.kind,id:d.id,fields}:{kind:d.kind,id:d.id}
}
const errors:Record<string,string>={
  WORK_RELATION_EXISTS:'这两部作品已按此方向建立了同类关系。请核对现有条目。',
  WORK_RELATION_CONFLICT:'作品或关系已更改。请保留所需文字，取消本次编辑并重新读取。',
  WORK_RELATION_SCOPE:'作品已归档或不属于此项目，请返回总览核对。',
  WORK_RELATION_INVALID:'请检查关系名称、说明长度和修改内容。',
  MIGRATION_COMMIT_UNKNOWN:'保存结果尚未确认。请用原请求核对，避免建立两次关系。',
}
const verbs={create:'新建关系',update:'编辑关系',retire:'解除关系',restore:'恢复关系'}
const actions={create:'保存关系',update:'保存修改',retire:'确认解除',restore:'确认恢复'}
function message(cause:unknown){
  const key=cause instanceof Error?cause.message:String(cause)
  return errors[key]??explain(cause)
}
function validate(data:Directory,projectId:string){
  if(data.projectId!==projectId||!/^[a-f0-9]{64}$/.test(data.snapshot))throw new Error('WORK_RELATION_SCOPE')
  const ids=new Set(data.works.map(w=>w.id))
  if(ids.size!==data.works.length||data.links.some(r=>!ids.has(r.source)||!ids.has(r.target)||r.source===r.target)){
    throw new Error('WORK_RELATION_SCOPE')
  }
  return data
}

export function WorkRelations({projectId,documentId,workId,onDirtyChange,onClose,onOpen,available}:Props){
  const [data,setData]=useState<Directory>()
  const [selected,pick]=useState(workId)
  const [retired,showRetired]=useState(false)
  const [query,search]=useState('')
  const [draft,setDraft]=useState<Draft>()
  const [busy,setBusy]=useState(false)
  const [error,fail]=useState('')
  const [notice,say]=useState('')
  const [version,reload]=useState(0)
  const [pending,keep]=useState<Request>()
  const active=useRef(false)
  const sending=useRef(false)
  const composing=useRef(false)
  const heading=useRef<HTMLHeadingElement>(null)
  const dirty=!!draft||!!pending||busy
  useLayoutEffect(()=>{onDirtyChange(dirty)},[dirty,onDirtyChange])
  const read=async()=>validate(await invoke<Directory>('work_relation_directory',{projectId,documentId}),projectId)
  useEffect(()=>{
    let live=true
    active.current=true
    fail('')
    setData(undefined)
    heading.current?.focus()
    void read().then(next=>{if(live)setData(next)}).catch(e=>{if(live)fail(message(e))})
    return ()=>{live=false;active.current=false}
  },[projectId,documentId,version])
  const works=data?.works??[]
  const links=data?.links??[]
  const workMap=new Map(works.map(w=>[w.id,w]))
  const activeWorks=works.filter(w=>!w.archived)
  const title=(id:string)=>workMap.get(id)?.title??'未找到作品'
  const counts=new Map<string,number>()
  for(const row of links)if(!row.retired)for(const key of [row.source,row.target])counts.set(key,1+(counts.get(key)??0))
  const selectedWork=workMap.get(selected)
  const canCreate=selectedWork&&!selectedWork.archived&&activeWorks.length>1
  const matches=(r:Link)=>!selected||r.source===selected||r.target===selected
  const visible=links.filter(matches)
  const term=query.trim().toLowerCase()
  const filtered=visible.filter(r=>r.retired===retired&&
    (!term||[title(r.source),title(r.target),r.relationType,r.description].some(v=>v.toLowerCase().includes(term))))
  function edit(next?:Draft){
    if(busy||pending)return
    say('');fail('');setDraft(next)
    onDirtyChange(!!next)
  }
  function newLink(){
    const target=activeWorks.find(w=>w.id!==selected)
    if(canCreate&&target)edit({kind:'create',source:selected,target:target.id,relationType:'',description:''})
  }
  async function submit(){
    if(!draft||!data||sending.current||composing.current)return
    sending.current=true;setBusy(true);fail('')
    let request=pending
    try{
      request??={projectId,documentId,commandId:crypto.randomUUID(),expectedSnapshot:data.snapshot,edit:encode(draft)}
      const result=await invoke<Receipt>('mutate_work_relation',{request})
      let next:Directory
      try{
        next=validate(result.directory,projectId)
        const row=next.links.find(r=>r.id===result.id)
        if(!row||(draft.id&&draft.id!==result.id)||row.source!==draft.source||row.target!==draft.target
           ||(!result.replayed&&(row.retired!==(draft.kind==='retire')||next.snapshot===request.expectedSnapshot)))throw new Error()
      }catch{throw new Error('MIGRATION_COMMIT_UNKNOWN')}
      if(!active.current)return
      keep(undefined);setData(next);setDraft(undefined);showRetired(next.links.find(v=>v.id===result.id)!.retired)
      pick(draft.source);search('')
      say(result.replayed?'已核对原操作，显示当前关系。':verbs[draft.kind]+'已保存。')
    }catch(cause){
      if(!active.current)return
      const key=cause instanceof Error?cause.message:String(cause)
      const uncertain=key==='MIGRATION_COMMIT_UNKNOWN'||!/^([A-Z]+_)+[A-Z]+$/.test(key)
      if(uncertain&&request){
        keep(request)
        fail(errors.MIGRATION_COMMIT_UNKNOWN)
      }else{
        // A replay on the original binding can establish a definite precondition failure.
        if(key in errors)keep(undefined)
        fail(message(cause))
      }
    }finally{
      sending.current=false
      if(active.current)setBusy(false)
    }
  }
  async function open(id:string){
    if(dirty||!onOpen||!data||composing.current||sending.current)return
    fail('');sending.current=true;setBusy(true)
    try{
      await onOpen(id,async()=>{
        const current=await read()
        return current.snapshot===data.snapshot&&current.works.some(w=>w.id===id&&!w.archived)
      })
    }catch(e){if(active.current)fail(message(e))}
    finally{sending.current=false;if(active.current)setBusy(false)}
  }
  const fixed=busy||!!pending
  const fields=draft?.kind==='update'||draft?.kind==='create'
  return <section className="work-relations"
    onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}>
    <header>
      <h2 tabIndex={-1} ref={heading}>作品关系</h2>
      <div className="spacer"/>
      <button disabled={dirty} onClick={()=>{say('');reload(v=>v+1)}}>重新读取</button>
      <button aria-label="关闭作品关系" disabled={busy} onClick={onClose}>关闭</button>
    </header>
    {error&&<p className="wr-error" role="alert">{error}</p>}
    {notice&&<p role="status">{notice}</p>}
    {!data?!error&&<p role="status">正在读取项目中的作品…</p>:
      <div className="wr-body">
        <aside>
          <h3>项目作品</h3>
          <button disabled={dirty} aria-pressed={!selected} onClick={()=>pick('')}>全部作品</button>
          {works.map(w=><button key={w.id} disabled={dirty} aria-pressed={selected===w.id} onClick={()=>pick(w.id)}>
            <span>{w.title}{w.archived?'（已归档）':''}</span>
            <small>{counts.get(w.id)??0}</small>
          </button>)}
        </aside>
        <main>
          {draft?<form aria-label={verbs[draft.kind]} onSubmit={e=>{e.preventDefault();void submit()}}>
            <h3>{verbs[draft.kind]}</h3>
            <p>从《{title(draft.source)}》指向《{title(draft.target)}》</p>
            {draft.kind==='create'&&<div className="wr-pair">
              <label>来源作品<select aria-label="来源作品" disabled={fixed} value={draft.source}
                onChange={e=>setDraft({...draft,source:e.target.value})}>
                {activeWorks.map(w=><option key={w.id} disabled={w.id===draft.target} value={w.id}>{w.title}</option>)}
              </select></label>
              <button type="button" disabled={fixed} onClick={()=>setDraft({...draft,source:draft.target,target:draft.source})}>交换方向</button>
              <label>目标作品<select aria-label="目标作品" disabled={fixed} value={draft.target}
                onChange={e=>setDraft({...draft,target:e.target.value})}>
                {activeWorks.map(w=><option key={w.id} disabled={w.id===draft.source} value={w.id}>{w.title}</option>)}
              </select></label>
            </div>}
            {fields?<><label>关系名称<input aria-label="关系名称" value={draft.relationType} placeholder="如 续作、改编自、同一世界" autoFocus required
              readOnly={fixed} onChange={e=>setDraft({...draft,relationType:e.target.value})}/></label>
              <label>关系说明<textarea aria-label="关系说明" rows={6} value={draft.description} readOnly={fixed}
                onChange={e=>setDraft({...draft,description:e.target.value})}/></label>
              <small>名称最多 100 字，说明最多 4,000 字。作品内容不会随关系改变。</small></>:
              <><strong>{draft.relationType}</strong><p>{draft.description}</p>
                <p>{draft.kind==='retire'?'解除后可在已解除列表中恢复。两部作品及其正文均保留。':'恢复两部作品间的原关系。'}</p></>}
            <div className="wr-actions">
              <button type="button" disabled={fixed} onClick={()=>edit()}>取消</button>
              <button className="wr-save" type="submit" disabled={busy||!!fields&&(!draft.relationType.trim()
                   ||[...draft.relationType].length>100||[...draft.description].length>4000)}>
                {busy?'正在保存…':pending?'核对保存':actions[draft.kind]}</button>
            </div>
          </form>:<>
          <div className="wr-toolbar">
            <h3>{selectedWork?.title??'全部作品'}</h3>
            <button className="wr-save" disabled={busy||!canCreate} onClick={newLink}>新建关系</button>
          </div>
          <div className="wr-tools">
            <button aria-pressed={!retired} disabled={busy} onClick={()=>showRetired(false)}>现有关联 · {visible.filter(r=>!r.retired).length}</button>
            <button aria-pressed={retired} disabled={busy} onClick={()=>showRetired(true)}>已解除 · {visible.filter(r=>r.retired).length}</button>
            <input type="search" aria-label="查找作品关系" placeholder="查找作品、关系或说明" value={query} onChange={e=>search(e.target.value)}/>
          </div>
          {activeWorks.length<2?<p>请在总览中准备至少两部活跃作品，再建立关系。</p>:
            !selected?<p>选择一部来源作品即可新建关系。</p>:
            selectedWork?.archived&&<p>已归档作品保留关联记录。恢复作品后可编辑或重建关系。</p>}
          {!filtered.length&&<p className="wr-empty">{term?'未找到匹配的记录。':retired?'还没有解除过关系。':'这里还没有作品关系。'}</p>}
          {filtered.map(row=>{
            const enabled=[row.source,row.target].every(key=>!workMap.get(key)?.archived)
            return <article key={row.id}>
              <div className="wr-names">
              {[row.source,row.target].map((key,index)=><div key={key}>
                {index===1&&<span>{row.relationType} →</span>}
                <button disabled={busy||!available.includes(key)||!onOpen||workMap.get(key)?.archived}
                  onClick={()=>void open(key)} aria-label={'打开作品 · '+title(key)}>
                  {title(key)}{workMap.get(key)?.archived?'（已归档）':''}
                </button>
              </div>)}
              </div>
              {row.description&&<p>{row.description}</p>}
              <div className="wr-actions"><small>第 {row.revision} 版 · {new Date(row.updatedAt).toLocaleString()}</small>
              {!row.retired&&<button disabled={busy||!enabled} onClick={()=>edit({...row,kind:'update'})}>编辑关系</button>}
              <button disabled={busy||(row.retired&&!enabled)} onClick={()=>edit({...row,kind:row.retired?'restore':'retire'})}>
                {row.retired?'恢复关系':'解除关系'}</button></div>
            </article>
          })}
          </>}
        </main>
      </div>}
  </section>
}
