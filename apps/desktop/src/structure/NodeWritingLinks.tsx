import {useEffect,useRef,useState} from 'react'
import {explain} from '../native'
import {variantNative,type Node} from '../variants/native'
import {exactNode,type NodeWritingTarget} from './nodeWriting'
interface Props {projectId:string;workId:string;nodeId:string;disabled:boolean;onOpen:(target:NodeWritingTarget)=>Promise<void>}
export function NodeWritingLinks(props:Props){return <Links key={JSON.stringify([props.projectId,props.workId,props.nodeId])} {...props}/>}
function Links({projectId,workId,nodeId,disabled,onOpen}:Props){
 const [expanded,setExpanded]=useState(false);const [node,setNode]=useState<Node>();const [loading,setLoading]=useState(true);const [opening,setOpening]=useState(false);const [error,setError]=useState('');const [reload,setReload]=useState(0);const alive=useRef(false);const composing=useRef(false)
 useEffect(()=>{if(!expanded)return;let current=true;alive.current=true;setLoading(true);setError('');void variantNative.list(projectId,workId).then(catalog=>{if(current)setNode(exactNode(catalog,nodeId))}).catch(e=>{if(current)setError(explain(e))}).finally(()=>{if(current)setLoading(false)});return()=>{current=false;alive.current=false}},[projectId,workId,nodeId,reload,expanded])
 async function open(target:NodeWritingTarget){if(disabled||opening||composing.current)return;setOpening(true);setError('');try{await onOpen(target)}catch(e){if(alive.current)setError(explain(e))}finally{if(alive.current)setOpening(false)}}
 return <section className="node-writing-links" aria-label="节点正文与剧本" onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}>
  <h4>节点正文与剧本</h4><p>打开已保存的原稿，关闭编辑器后返回此节点。</p>
  <button disabled={disabled||opening||(expanded&&loading)} onClick={()=>{if(!expanded)setExpanded(true);else setReload(n=>n+1)}}>{expanded?'重新读取节点文稿':'读取节点文稿'}</button>
  {expanded&&(loading?<p role="status">正在读取节点文稿…</p>:<>
   {!node&&<p>此节点没有可写正文的层级，或已归档。</p>}
   {node&&<><h5>正文变体</h5>{node.variants.length?<ul>{node.variants.map(v=><li key={v.id}><button disabled={disabled||opening} onClick={()=>void open({kind:'variant',nodeId,nodeRevision:node.revision,variantId:v.id,revision:v.revision})}>{v.name}{v.isPrimary?' · 主正文':''}{v.reference?' · 引用':''}</button></li>)}</ul>:<p>尚无正文变体。</p>}
    <h5>节点剧本</h5>{node.screenplays?.length?<ul>{node.screenplays.map(v=><li key={v.documentId}><button disabled={disabled||opening} onClick={()=>void open({kind:'screenplay',nodeId,nodeRevision:node.revision,variantId:v.variantId,sourceVariantId:v.sourceVariantId,documentId:v.documentId,revision:v.revision})}>{v.title}</button></li>)}</ul>:<p>尚无活动节点剧本。</p>}</>}
  </>)}{error&&<p role="alert">{error}</p>}
 </section>
}
