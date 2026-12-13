import {useEffect,useRef} from 'react'
import {native} from '../native'
import type {Writer} from '../useWriter'
import {structures} from './structureApi'
import {resolveNodeWriting,type NodeWritingDestination,type NodeWritingOrigin,type NodeWritingTarget} from './nodeWriting'
export function useNodeWritingNavigation(writer:Writer,onOpen:(target:NodeWritingDestination)=>Promise<void>,onReturn:(origin:NodeWritingOrigin,archived:boolean)=>void){
 const origin=useRef<NodeWritingOrigin|undefined>(undefined);const projectId=writer.project?.id
 useEffect(()=>{origin.current=undefined},[projectId])
 return {
  async open(target:NodeWritingTarget,scene:boolean){
   const current=writer.currentDocument();if(!current)throw Error('原小说文稿已不可用。')
   const source:NodeWritingOrigin={projectId:current.projectId,workId:current.work.id,documentId:current.work.documentId,chapterId:current.chapterId,nodeId:target.nodeId,scene}
   let failure:unknown
   const ok=await writer.openDocument(async()=>{try{const destination=await resolveNodeWriting(source.projectId,source.workId,target);await onOpen(destination);origin.current=source}catch(e){failure=e;throw e}})
   if(!ok)throw failure??Error('当前正文尚未确认保存，请完成输入或保存后重试。')
  },
  async close(){
   const source=origin.current;origin.current=undefined
   if(!source||writer.project?.id!==source.projectId)return
   let archived=false
   await writer.navigateDocument(async()=>{
    const project=await native.refreshProject(source.projectId)
    if(!project.works.some(w=>w.id===source.workId&&w.documentId===source.documentId))throw Error('来源小说文稿已不可用，已保留当前写作区。')
    const view=await structures.read(source.projectId,source.workId,source.documentId)
    const node=view.nodes.find(n=>n.id===source.nodeId)
    if(view.workId!==source.workId||view.documentId!==source.documentId||!node)throw Error('来源节点已不可用，请重新读取故事骨架。')
    archived=node.archived
    return {project,documentId:source.documentId,chapterId:source.chapterId}
   },()=>onReturn(source,archived))
  },
  clear(){origin.current=undefined},
 }
}
