import {useEffect,useRef,useState} from 'react'
import {loadPersonalContext} from '../characters/native'
import type {PersonalContext} from '../characters/context'
import {arcFields} from './model'
import {readArcGraph,type ArcField,type ArcReference,type ArcVersion,type CharacterArc} from './types'

export interface ImportedFields {
  reference:ArcReference
  sourceName:string
  previous:CharacterArc
  imported:CharacterArc
}
type Choice=PersonalContext['arcs'][number]
interface Props {
  projectId:string; workId:string; workTitle:string; draft:CharacterArc
  applied:ImportedFields|null; apply:(entry:ImportedFields)=>void; undo:()=>void
}
export function retainedFields(entry:ImportedFields,arc:CharacterArc) {
  return entry.reference.fields.filter(key=>arc[key]===entry.imported[key])
}
function Entries({projectId,workId,workTitle,draft,apply}:Omit<Props,'applied'|'undo'>){
  const [choices,setChoices]=useState<Choice[]>(),[selected,select]=useState('')
  const [history,setHistory]=useState<{id:string;head:number;rows:ArcVersion[]}>(),[version,selectVersion]=useState('')
  const [fields,setFields]=useState<ArcField[]>([]),[preview,setPreview]=useState<ImportedFields|null>(null)
  const [error,setError]=useState(''),[attempt,retry]=useState(0),[checking,setChecking]=useState(false)
  const ticket=useRef(0),current=useRef(draft)
  current.current=draft
  const choice=choices?.find(c=>c.id===selected)
  const source=history?.id===selected?history.rows.find(v=>v.id===version):undefined
  const differing=fields.filter(k=>source && draft[k]!==source.arc[k])
  useEffect(()=>{
    let active=true
    setError('');setChoices(undefined);select('');setPreview(null);setFields([])
    loadPersonalContext(projectId,draft.characterId).then(context=>{
      if(context.projectId!==projectId||context.characterId!==draft.characterId)throw Error('人物身份已变化。')
      if(active)setChoices(context.arcs.filter(a=>a.workId!==workId))
    }).catch(()=>{if(active)setError('无法核对当前人物的作品弧光。')})
    return ()=>{active=false;ticket.current++}
  },[projectId,workId,draft.characterId,attempt])
  useEffect(()=>{
    const key=++ticket.current
    setHistory(undefined);selectVersion('');setFields([]);setPreview(null);setChecking(false)
    if(choice){
      setError('')
      readArcGraph(projectId,choice.workId).then(graph=>{
        if(key!==ticket.current)return
        const arc=graph.arcs.find(a=>a.id===choice.id&&a.characterId===draft.characterId)
        if(!arc)throw Error('来源弧光已不可用。')
        const rows=graph.arcHistory.filter(v=>v.arcId===arc.id&&v.arc.characterId===arc.characterId&&v.action!=='removed')
          .sort((a,b)=>b.version-a.version)
        setHistory({id:arc.id,head:arc.version,rows})
        selectVersion(rows[0]?.id??'')
      }).catch(()=>{if(key===ticket.current)setError('来源作品或弧光已归档、已变化，或版本无法核实。')})
    }
    return ()=>{++ticket.current}
  },[projectId,draft.characterId,choice])
  async function bring(entry:ImportedFields){
    const key=++ticket.current
    setChecking(true);setError('')
    try{
      const ref=entry.reference
      const fresh=await readArcGraph(projectId,ref.workId)
      if(ticket.current!==key)return
      const arc=fresh.arcs.find(a=>a.id===ref.arcId&&a.characterId===draft.characterId&&a.version===ref.headVersion)
      const stored=fresh.arcHistory.find(v=>v.id===ref.historyId&&v.arcId===ref.arcId&&v.version===ref.version&&
        v.arc.characterId===draft.characterId&&v.action!=='removed')
      if(!arc||!stored||ref.fields.some(k=>stored.arc[k]!==entry.imported[k]))throw Error('来源版本已变化，请重读参照。')
      if(ref.fields.some(k=>current.current[k]!==entry.previous[k]))throw Error('本作草稿已变化，请重新预览替换的字段。')
      apply(entry)
    }catch(e){if(key===ticket.current){setError(e instanceof Error?e.message:'无法重新核对来源版本。');setPreview(null)}}
    finally{if(key===ticket.current)setChecking(false)}
  }
  return <section aria-label="跨作品弧光参照" className="arc-reference">
    <p>当前草稿属于《{workTitle}》。选择同一人物在其他作品中登记的弧光版本。</p>
    {error&&<p role="alert">{error} <button type="button" onClick={()=>retry(a=>a+1)}>重读参照</button></p>}
    {!choices&&!error&&<p role="status">读取此人的作品弧光…</p>}
    {choices && (choices.length?<label>参照作品<select aria-label="参照作品" value={selected} disabled={checking} onChange={e=>select(e.target.value)}>
      <option value="">选择来源作品</option>{choices.map(c=><option key={c.id} value={c.id}>{c.work} · {c.type} · {c.id}</option>)}</select></label>:
      <p>此规范人物在其他作品中没有登记弧光。</p>)}
    {choice && history?.id===choice.id && (history.rows.length?<label>参照版本<select aria-label="参照版本" disabled={checking} value={version} onChange={e=>{
      selectVersion(e.target.value);setFields([]);setPreview(null)
    }}>{history.rows.map(v=><option key={v.id} value={v.id}>v{v.version} · {v.arc.arcType}</option>)}</select></label>:
      <p>来源弧光没有可核实的历史版本。</p>)}
    {choice&&source&&history&&<><table><caption>《{workTitle}》草稿与《{choice.work}》v{source.version}</caption>
      <thead><tr><th>带入字段</th><th>本作草稿</th><th>来源版本</th></tr></thead><tbody>{arcFields.map(([key,label])=>
        <tr key={key}><th scope="row"><label><input type="checkbox" aria-label={'带入'+label} checked={differing.includes(key)}
          disabled={checking||source.arc[key]===draft[key]} onChange={e=>{setPreview(null);setFields(current=>e.target.checked?[...current,key]:current.filter(k=>k!==key))}}/>{label}</label></th>
          <td>{draft[key]||'未填写'}</td><td>{source.arc[key]||'未填写'}</td></tr>)}</tbody></table>
      {preview?<div role="group" aria-label="确认替换草稿字段"><p>将替换《{workTitle}》当前未保存草稿中的 {preview.reference.fields.length} 项。保存前可以撤销。</p>
        <dl>{arcFields.filter(([k])=>preview.reference.fields.includes(k)).map(([k,label])=><div key={k}><dt>{label}</dt>
          <dd>{preview.previous[k]||'未填写'} → {preview.imported[k]||'未填写'}</dd></div>)}</dl>
        <button type="button" disabled={checking} onClick={()=>setPreview(null)}>返回选择</button>
        <button type="button" disabled={checking} onClick={()=>void bring(preview)}>确认带入本作草稿</button></div>:
        <button type="button" disabled={!differing.length||checking} onClick={()=>setPreview({sourceName:choice.work,previous:{...draft},imported:source.arc,
          reference:{workId:choice.workId,arcId:choice.id,historyId:source.id,version:source.version,headVersion:history.head,fields:differing}})}>预览字段替换</button>}
      <details><summary>参照来源标识</summary><code>{choice.workId} / {source.arc.characterId} / {source.arcId} / {source.id}</code></details>
    </>}
  </section>
}

export function ArcReferencePanel(props:Props){
  const [open,setOpen]=useState(false)
  if(props.applied){
    const entry=props.applied,kept=retainedFields(entry,props.draft)
    return <section className="arc-reference" aria-label="已带入的参照"><strong>《{entry.sourceName}》v{entry.reference.version} · 草稿参照</strong>
      {arcFields.filter(([k])=>entry.reference.fields.includes(k)).map(([k,label])=><p key={k}>{label} · {kept.includes(k)?'保持参照值':'已手工调整'}</p>)}
      <p>撤销时会恢复仍保持参照值的字段。带入后手工修改的内容会保留。</p><button type="button" onClick={props.undo}>撤销本次带入</button></section>
  }
  return <><button type="button" aria-expanded={open} onClick={()=>setOpen(v=>!v)}>跨作品参照</button>
    {open&&<Entries {...props}/>}</>
}
