import type { Project } from '../native'
import type { SearchNavigationTarget as Target } from '../search/navigation'
import { worksApi } from '../worksApi'
import { structures,type StoryNode } from './structureApi'
import { nodeSearchFields } from './sceneSearchFields'

export async function prepareNodeSearch(project:Project,target:Target,sourceDocument:string,
  verifyRecord:(target:Target,row:StoryNode|undefined)=>unknown,
  verifyText:(target:Target,fields:Record<string,string>)=>void){
  if(!target.context.workId)throw new Error('无法核对节点作品。')
  const scopeWork=target.context.workId
  const selectedDocument=target.context.documentId??(project.works.some(w=>w.id===scopeWork&&w.documentId===sourceDocument)?sourceDocument:
    (await worksApi.list(project.id)).find(w=>w.id===scopeWork&&!w.archived)?.documentId)
  if(!selectedDocument)throw new Error('此作品有多份小说文稿或暂无可用文稿，请先打开要使用的文稿再定位此节点。')
  const data=await structures.read(project.id,scopeWork,selectedDocument)
  if(data.documentId!==selectedDocument||data.workId!==scopeWork)throw new Error('故事骨架的文稿身份已变化。')
  const row=data.nodes.find(r=>r.id===target.id)
  verifyRecord(target,row)
  verifyText(target,nodeSearchFields(row!,data.sceneAvailable===true))
  if(!project.works.some(w=>w.documentId===data.documentId&&w.id===scopeWork))throw new Error('当前故事骨架未提供可核对的文稿。')
  return {documentId:data.documentId,structure:data}
}
