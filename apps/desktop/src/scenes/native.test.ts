import { expect, it } from 'vitest'
import { fromNativeStructure, toNativeSceneAction } from './native'
import { clueCommand, validateClues } from './clues'
import { editScene } from './draft'
import { indexScenes } from './catalog'
import type { StructureView } from '../structure/structureApi'

function fixture():StructureView {
  const node=(id:string,order:number)=>({id,order,parentId:null,levelId:'scene',archived:false,archiveRootId:null,revision:2,
    title:id,summary:'摘要',notes:'保持原备注',attributes:{'原属性':'保留'},primaryVariantId:null})
  return {workId:'w',revision:8,documentId:'doc',documentRevision:3,selectedId:null,templateId:'t',sceneAvailable:true,
    templates:[{id:'t',name:'场景',version:1,description:'',levels:[{id:'scene',index:1,name:'场',kind:'terminal',allowChildren:false}]}],
    nodes:[{...node('source',0),status:'planned',scene:{schema:'vss.scene.v1',goal:'找到钥匙',conflict:'门锁',outcome:'',time:'黄昏',place:'港口',progress:35,
      clues:[{id:'clue-a',text:'一张照片',targetId:'target'},{id:'clue-b',text:'另一张照片',targetId:'target'}]}},
      {...node('target',1),archived:true,archiveRootId:'target'},node('active',1)],
    links:[{id:'link',nodeId:'source',documentId:'doc',chapterId:'chapter',variantId:'variant',chapterTitle:'第一章',chapterArchived:false}],history:[]}
}

it('projects native scene details and existing links without rewriting generic notes or attributes',()=>{
  const view=fixture()
  const board=fromNativeStructure('p',view,'scene','作品')
  expect(board.structureOnly).toBeUndefined()
  expect(board.nodes.find(n=>n.id==='source')).toMatchObject({status:'planned',goal:'找到钥匙',progress:35,documentIds:['doc']})
  expect(board.documents[0].id).toBe('doc')
  expect(board.readOnlyReferences).toEqual(['character','event','document'])
  expect(board.archivedScenes?.[0]).toEqual({id:'target',title:'target',revision:2})
  expect(()=>validateClues(board)).not.toThrow()
  const node=board.nodes.find(n=>n.id==='source')!
  const edit=editScene(board,node.id,{...node,summary:'场景保存\r\n𠮷'})
  expect(toNativeSceneAction('p',view,'scene',edit)).toEqual({kind:'scene',sceneLevelId:'scene',change:{kind:'edit',nodeId:'source',revision:2,fields:edit.fields}})
  expect(view.nodes[0].notes).toBe('保持原备注')
  expect(view.nodes[0].attributes).toEqual({'原属性':'保留'})
})

it('can reopen exactly one clue whose payoff scene is archived, with its actual node revision',()=>{
  const view=fixture()
  const board=fromNativeStructure('p',view,'scene','作品')
  const command=clueCommand(board,{kind:'reopenClue',clueId:'clue-a'})
  expect(command).toMatchObject({kind:'reopenClue',clueId:'clue-a',nodeId:'source',targetId:'target',targetRevision:2})
  expect(toNativeSceneAction('p',view,'scene',command)).toMatchObject({kind:'scene',change:{clueId:'clue-a'}})
  expect(board.clues).toHaveLength(2)
  expect(()=>clueCommand(board,{kind:'resolveClue',clueId:'clue-a',targetId:'target'})).toThrow()
})

it('preserves a structure-only board before migration and rejects stale or foreign write credentials',()=>{
  const view=fixture()
  const board=fromNativeStructure('p',view,'scene','作品')
  const command=clueCommand(board,{kind:'addClue',nodeId:'source',text:'另一条线索'})
  expect(fromNativeStructure('p',{...view,sceneAvailable:false},'scene','作品').structureOnly).toBe(true)
  expect(()=>toNativeSceneAction('foreign',view,'scene',command)).toThrow()
  expect(()=>toNativeSceneAction('p',{...view,revision:9},'scene',command)).toThrow()
  expect(()=>toNativeSceneAction('p',{...view,sceneAvailable:false},'scene',command)).toThrow()
})

it('projects formal event IDs once while preserving independent presentation records and catalog concurrency',()=>{
 const view=fixture()
 const usage:import('../presentations/types').UsageCatalog={available:true,projectId:'p',snapshot:'live-a',revision:2,
  works:[],nodes:[],characters:[{id:'person',name:'阿宁',revision:1,archived:false}],events:[{id:'event',name:'来信',revision:1,archived:false}],
  eventWorkLinks:[{id:'ewl',eventId:'event',workId:'w',active:true}],characterWorkLinks:[{id:'cwl',characterId:'person',workId:'w',name:'本作阿宁',revision:1,active:true}],
  sceneCharacters:[{id:'cast',characterWorkLinkId:'cwl',characterId:'person',workId:'w',nodeId:'source',description:'',archived:false,revision:1,metadata:{}}],incidentProfiles:[],
  presentations:['one','two'].map(id=>({id,eventWorkLinkId:'ewl',eventId:'event',workId:'w',nodeId:'source',presentationType:'回忆',viewpointCharacterId:null,revealOrder:0,isPrimary:false,description:id,archived:false,revision:1,metadata:{}}))}
 const board=fromNativeStructure('p',view,'scene','作品',usage);const node=board.nodes.find(n=>n.id==='source')!
 expect(node.eventIds).toEqual(['event']);expect(node.characterIds).toEqual(['person']);expect(usage.presentations).toHaveLength(2)
 const command=editScene(board,node.id,{...node,goal:'保留两次呈现'})
 expect(toNativeSceneAction('p',view,'scene',command,usage)).toMatchObject({change:{fields:{eventIds:['event'],characterIds:['person']}}})
 expect(()=>toNativeSceneAction('p',view,'scene',command,{...usage,snapshot:'live-b'})).toThrow()
 expect(view.nodes[0]).not.toHaveProperty('eventIds')
})

it('keeps links in both novel documents while requiring the selected document for scene commands',()=>{
  const view=fixture()
  view.links.push({id:'link-2',nodeId:'source',documentId:'sibling',chapterId:'chapter-2',variantId:'branch',
    chapterTitle:'乙稿的章节',chapterArchived:false})
  const board=fromNativeStructure('p',view,'scene','作品',undefined,[{documentId:'sibling',title:'乙稿'}])
  expect(board.documents.map(item=>[item.id,item.name])).toEqual([['doc','作品 · 正文'],['sibling','乙稿']])
  const scene=board.nodes.find(item=>item.id==='source')!
  expect(indexScenes(board).filter([scene],'乙稿','')).toEqual([scene])
  expect(board.chapterLinks?.map(link=>link.documentId)).toEqual(['doc','sibling'])
  const request=editScene(board,scene.id,{...scene,summary:'共享场序'})
  expect(toNativeSceneAction('p',view,'scene',request)).toMatchObject({change:{fields:{documentIds:['doc','sibling']}}})
  expect(()=>toNativeSceneAction('p',{...view,documentId:'sibling'},'scene',request)).toThrow()
})
