import type { StoryNode } from './structureApi'

export const sceneSearchLabels = [
  ['goal','场景目标'],['conflict','场景冲突'],['outcome','场景结果'],['time','时间'],['place','地点'],
] as const
const pointer=(key:string)=>key.replace(/~/g,'~0').replace(/\//g,'~1')

/** Field paths match the native search projection; clue IDs remain identities. */
export function nodeSearchFields(node:StoryNode,sceneAvailable:boolean):Record<string,string>{
  const fields:Record<string,string>={title:node.title,summary:node.summary,description:node.notes}
  for(const [key,value] of Object.entries(node.attributes))fields['attributes/'+pointer(key)]=value
  if(sceneAvailable&&node.scene?.schema==='vss.scene.v1'){
    for(const [key] of sceneSearchLabels)fields['scene/'+key]=node.scene[key]
    node.scene.clues.forEach((clue,index)=>{fields[`scene/clues/${index}/text`]=clue.text})
  }
  return fields
}
