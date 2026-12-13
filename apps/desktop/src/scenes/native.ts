import type { UsageCatalog } from '../presentations/types'
import type { Action, StructureView } from '../structure/structureApi'
import { fromStructure, toStructureMove } from './structure'
import type { SceneBoardData, SceneCommand } from './types'

function linkedDocuments(view:StructureView) {
  return new Set([view.documentId,...view.links.map(link=>link.documentId)])
}

/** Native reads already validate node, chapter, clue and relation ownership. */
export function fromNativeStructure(projectId:string, view:StructureView, levelId:string, workTitle:string, usage?:UsageCatalog,
  catalog:readonly {documentId:string;title:string}[]=[]):SceneBoardData {
  const documents=linkedDocuments(view)
  const titles=new Map(catalog.map(item=>[item.documentId,item.title]))
  const base=fromStructure(projectId,view,levelId,documents)
  if (!view.sceneAvailable) return base
  const nodes=new Map(view.nodes.map(node=>[node.id,node]))
  const statuses=new Map([['draft','草稿'],['planned','已规划'],['revised','已修订'],['complete','已完成']])
  for (const node of view.nodes) if (node.status && !statuses.has(node.status)) statuses.set(node.status,node.status)
  return {
    ...base, structureOnly:undefined,
    snapshot:usage?.available?JSON.stringify([base.snapshot,usage.snapshot]):base.snapshot,
    characters:usage?.available?usage.characterWorkLinks.filter(l=>l.active&&l.workId===view.workId&&usage.characters.some(c=>c.id===l.characterId&&!c.archived)).map(l=>({id:l.characterId,name:l.name,projectId,workId:view.workId})):base.characters,
    events:usage?.available?usage.eventWorkLinks.filter(l=>l.active&&l.workId===view.workId&&usage.events.some(e=>e.id===l.eventId&&!e.archived)).map(l=>({id:l.eventId,name:usage.events.find(e=>e.id===l.eventId)!.name,projectId,workId:view.workId})):base.events,
    readOnlyReferences:['character','event','document'],
    nodes:base.nodes.map(node=>{
      const original=nodes.get(node.id)!
      const scene=original.scene
      return {...node,characterIds:usage?.available?[...new Set(usage.sceneCharacters.filter(r=>!r.archived&&r.nodeId===node.id).map(r=>r.characterId))]:node.characterIds,
        eventIds:usage?.available?[...new Set(usage.presentations.filter(r=>!r.archived&&r.nodeId===node.id).map(r=>r.eventId))]:node.eventIds,status:original.status??'draft',goal:scene?.goal??'',conflict:scene?.conflict??'',
        outcome:scene?.outcome??'',time:scene?.time??'',place:scene?.place??'',progress:scene?.progress??0,
        documentIds:[...new Set(view.links.filter(link=>link.nodeId===node.id).map(link=>link.documentId))]}
    }),
    statuses:[...statuses].map(([id,name])=>({id,name})),
    documents:[...documents].map(id=>({id,projectId,workId:view.workId,name:titles.get(id) ??
      (id===view.documentId ? workTitle+' · 正文' : '其他关联文稿')})),
    archivedScenes:view.nodes.filter(n=>n.archived&&n.levelId===levelId).map(n=>({id:n.id,title:n.title,revision:n.revision})),
    clues:view.nodes.filter(n=>!n.archived&&n.levelId===levelId).flatMap(n=>
      (n.scene?.clues??[]).map(clue=>({...clue,workId:view.workId,sourceId:n.id}))),
  }
}

/** The native request carries its own Work and node revisions, never a historical view. */
export function toNativeSceneAction(projectId:string,view:StructureView,levelId:string,command:SceneCommand,usage?:UsageCatalog):Action {
  const board=fromNativeStructure(projectId,view,levelId,'正文',usage)
  if(command.snapshot!==board.snapshot)throw new Error('故事规划版本已变化，请保留输入并重新读取。')
  if (command.kind==='move') return toStructureMove(projectId,view,levelId,{...command,snapshot:fromStructure(projectId,view,levelId,linkedDocuments(view)).snapshot},linkedDocuments(view)).action
  if (!view.sceneAvailable || command.projectId!==projectId || command.workId!==view.workId ||
      command.templateId!==view.templateId || command.snapshot!==board.snapshot) throw new Error('故事规划版本已变化，请保留输入并重新读取。')
  const {projectId:_project,workId:_work,templateId:_template,snapshot:_snapshot,...change}=command
  return {kind:'scene',sceneLevelId:levelId,change}
}
