import {useEffect,useState} from 'react'
import {loadPersonalContext} from '../characters/native'
import {arcFields} from './model'
import {readArcGraph,type ArcReference,type ArcVersion} from './types'

export function StoredArcReference({projectId,characterId,reference}:{projectId:string;characterId:string;reference:ArcReference}){
  const [open,setOpen]=useState(false),[record,setRecord]=useState<ArcVersion>(),[workName,setWorkName]=useState(''),[error,setError]=useState('')
  useEffect(()=>{
    if(!open)return
    let active=true
    setError('');setRecord(undefined);setWorkName('')
    loadPersonalContext(projectId,characterId).then(context=>{
      if(active&&context.projectId===projectId&&context.characterId===characterId){
        const title=context.arcs.find(a=>a.workId===reference.workId&&a.id===reference.arcId)?.work
        if(title)setWorkName(title)
      }
    }).catch(()=>{})
    readArcGraph(projectId,reference.workId).then(graph=>{
      const source=graph.arcHistory.find(v=>v.id===reference.historyId&&v.arcId===reference.arcId&&v.version===reference.version&&
        v.arc.characterId===characterId&&v.action!=='removed')
      if(!source)throw Error('来源版本已不可用。')
      if(active)setRecord(source)
    }).catch(()=>{if(active)setError('来源作品或版本不可用，仍保留提交时的参照标识。')})
    return ()=>{active=false}
  },[open,reference,projectId,characterId])
  return <section className="arc-reference" aria-label="本版字段来源">
    <h4>本版字段来源{workName&&' · 《'+workName+'》'} · v{reference.version}</h4><p>{arcFields.filter(([k])=>reference.fields.includes(k)).map(([,label])=>label).join('、')}</p>
    <button type="button" aria-expanded={open} onClick={()=>setOpen(v=>!v)}>查看参照版本</button>
    {open&&(error?<p role="alert">{error}</p>:record?<dl>{arcFields.filter(([k])=>reference.fields.includes(k)).map(([key,label])=>
      <div key={key}><dt>{label}</dt><dd>{record.arc[key]||'未填写'}</dd></div>)}</dl>:<p role="status">正在核对历史版本…</p>)}
    <details><summary>作品、弧光与版本标识</summary><code>{reference.workId} / {reference.arcId} / {reference.historyId}</code></details>
  </section>
}
