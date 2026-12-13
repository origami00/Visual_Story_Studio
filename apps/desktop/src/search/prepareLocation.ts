import { invoke } from '@tauri-apps/api/core'
import type { Project } from '../native'
import { worksApi,type WorkSummary } from '../worksApi'
import { castNative } from '../characters/native'
import type { CharacterData } from '../characters/types'
import type { WorldbookData } from '../worldbook/types'
import { readEventGraph,type EventGraph } from '../events/types'
import { readTimelineGraph,type TimelineGraph } from '../timelines/types'
import { structures,type StructureView } from '../structure/structureApi'
import type { StoryTool } from '../StoryWorkspace'
import { editorText } from '../lineEndings'
import { proseLocation } from './locate'
import type { SearchNavigationTarget as Target } from './navigation'
export type { StoryInitialLocation as StoryLocation } from '../storyLocation'
import type { StoryInitialLocation as StoryLocation } from '../storyLocation'
export interface StoryInitialData {
  maps?:import('../maps/api').MapData;assets?:import('../assets/api').AssetLibrary;boards?:import('../boards/model').BoardGraph
  cast?:CharacterData;lore?:WorldbookData;events?:EventGraph;timelines?:TimelineGraph}
export interface ScriptDestination {
  snapshot: import('../screenplay/session').ScriptSnapshot
  location: import('./screenplayLocation').ScriptLocation
  Editor: typeof import('../screenplay/NativeScreenplay').NativeScreenplay
}
export interface PreparedLocation {script?:ScriptDestination;documentId:string;chapterId?:string;kind:'screenplay'|'prose'|'work'|'story'|'structure';tool?:StoryTool;location?:StoryLocation;data?:StoryInitialData;rows?:WorkSummary[];structure?:StructureView;target:Target}
function record(target:Target,row:{id:string;revision?:number;archived?:boolean}|undefined){if(!row||row.archived||row.revision!==undefined&&row.revision!==target.revision)throw new Error('目标已变化、隐藏或归档，请重新搜索。');return row}
function text(target:Target,fields:Record<string,string>){const span=target.selection;if(span){const value=fields[span.field];if(value===undefined)throw new Error('此字段尚未支持精确定位。请查看上下文或选择已支持的引用。');if(editorText(value).slice(span.start,span.end)!==span.text)throw new Error('命中文字已变化，请重新搜索。')}}
export function pointer(key:string){return key.replace(/~/g,'~0').replace(/\//g,'~1')}
export async function prepareLocation(project:Project,target:Target,sourceDocument:string):Promise<PreparedLocation>{
 if(project.id!==target.projectId)throw new Error('当前项目已变化。')
 if (target.kind === 'text' || target.kind === 'document') {
   const documentId = target.kind === 'document' ? target.id : target.context.documentId
   if (documentId && project.scripts?.some(row => row.documentId === documentId)) {
     const [{ NativeScreenplay }, { openScreenplay }, { screenplayLocation }] = await Promise.all([
       import('../screenplay/NativeScreenplay'), import('../screenplay/native'), import('./screenplayLocation'),
     ])
     const snapshot = await openScreenplay(project.id, documentId)
     const location = screenplayLocation(project, target, snapshot)
     // The script owns its own save session. Keep the originating manuscript behind it.
     return { kind: 'screenplay', documentId: sourceDocument, target, script: { snapshot, Editor: NativeScreenplay, location } }
   }
   const location = proseLocation(project, target)
   return { kind: 'prose', documentId: location.work.documentId, chapterId: location.chapter.id, target }
 }
 const base={documentId:sourceDocument,target}
 if(target.kind==='mapMarker'||target.kind==='assetVersion'||target.kind==='boardCard'){
   const {prepareMedia}=await import('./prepareMedia')
   return prepareMedia(project,target,sourceDocument,text)
 }
 if(target.kind==='work'){const rows=await worksApi.list(project.id);const row=rows.find(r=>r.id===target.id);record(target,row);text(target,{title:row!.title,description:row!.description});return {...base,kind:'work',rows}}
 if(target.kind==='character'){
  const data=await castNative.load(project.id);const person=data.characters.find(c=>c.id===target.id);record(target,person)
  const fields:Record<string,string>={title:person!.name,description:person!.description,category:person!.characterType}
  if(target.occurrence){const link=data.links.find(l=>l.id===target.occurrence&&l.characterId===person!.id&&l.active&&l.workId===target.context.workId);if(!link)throw new Error('人物作品内记录已变化。');fields.workDisplayName=link.displayName??'';fields.workRole=link.roleDescription;for(const [key,value]of Object.entries(link.localProfile))fields['profile/'+pointer(key)]=value!}
  else{person!.aliases.forEach((value,i)=>fields['aliases/'+i]=value);for(const[key,value]of Object.entries(person!.profile))fields['profile/'+pointer(key)]=value!}
  text(target,fields);return {...base,kind:'story',tool:'cast',location:{kind:target.kind,id:target.id,documentId:sourceDocument},data:{cast:data}}
 }
 if(['loreEntity','world','settingRule'].includes(target.kind)){
  const data=await invoke<WorldbookData>('worldbook_directory',{projectId:project.id});const row=target.kind==='loreEntity'?data.entities.find(r=>r.id===target.id):target.kind==='world'?data.worlds.find(r=>r.id===target.id):data.rules.find(r=>r.id===target.id);record(target,row)
  const fields:Record<string,string>={title:row!.name,description:row!.description}
  if(target.kind==='loreEntity'){const entity=data.entities.find(r=>r.id===target.id)!;fields.category=entity.entityType;entity.attributes.forEach((a,i)=>{fields['attributes/'+i+'/name']=a.name;fields['attributes/'+i+'/value']=a.value});entity.sources.forEach((value,i)=>fields['sources/'+i]=value)}
  text(target,fields);return {...base,kind:'story',tool:'lore',location:{kind:target.kind,id:target.id,documentId:sourceDocument},data:{lore:data}}
 }
 if(target.kind==='storyEvent'){
  const data=await readEventGraph(project.id);const row=data.events.find(r=>r.id===target.id);record(target,row);text(target,{title:row!.title,description:row!.description,category:row!.eventCategory});return {...base,kind:'story',tool:'events',location:{kind:target.kind,id:target.id,documentId:sourceDocument},data:{events:data}}
 }
 if(target.kind==='timeline'){
  const data=await readTimelineGraph(project.id);const row=data.timelines.find(r=>r.id===target.id);record(target,row);text(target,{title:row!.name,description:row!.description});return {...base,kind:'story',tool:'timelines',location:{kind:target.kind,id:target.id,documentId:sourceDocument},data:{timelines:data}}
 }
 if(target.kind==='storyNode'){
  if(!target.context.workId)throw new Error('无法核对节点作品。');const scopeWork=target.context.workId;const selectedDocument=target.context.documentId??(project.works.some(w=>w.id===scopeWork&&w.documentId===sourceDocument)?sourceDocument:(await worksApi.list(project.id)).find(w=>w.id===scopeWork&&!w.archived)?.documentId);if(!selectedDocument)throw new Error('此作品有多份小说文稿或暂无可用文稿，请先打开要使用的文稿再定位此节点。');const data=await structures.read(project.id,scopeWork,selectedDocument);if(data.documentId!==selectedDocument)throw new Error('故事骨架的文稿身份已变化。');const row=data.nodes.find(r=>r.id===target.id);record(target,row);const fields:Record<string,string>={title:row!.title,summary:row!.summary,description:row!.notes};for(const[key,value]of Object.entries(row!.attributes))fields['attributes/'+pointer(key)]=value;text(target,fields)
  if(!project.works.some(w=>w.documentId===data.documentId&&w.id===target.context.workId))throw new Error('当前故事骨架未提供可核对的文稿。');return {...base,kind:'structure',documentId:data.documentId,structure:data}
 }
 throw new Error('此类型当前尚未支持精确定位。可查看上下文或选择已支持的引用；不会打开目录首页代替定位。')
}
