import { invoke } from '@tauri-apps/api/core'
import type { Project } from '../native'
import { worksApi,type WorkSummary } from '../worksApi'
import { castNative } from '../characters/native'
import type { CharacterData } from '../characters/types'
import type { WorldbookData } from '../worldbook/types'
import { readEventGraph,type EventGraph } from '../events/types'
import { models, readTimelineGraph,type TimelineGraph } from '../timelines/types'
import type { StructureView } from '../structure/structureApi'
import type { StoryTool } from '../StoryWorkspace'
import { editorText } from '../lineEndings'
import { openScreenplay } from '../screenplay/native'
import { variantNative } from '../variants/native'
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
export interface VariantDestination {
  workId: string
  title: string
  preferredVariantId: string
  catalog: import('../variants/native').Catalog
  Editor: typeof import('../variants/VariantStudio').VariantStudio
}
export interface PreparedLocation {
  script?:ScriptDestination
  variant?:VariantDestination
  annotation?:ReturnType<typeof import('./annotationLocation').annotationLocation>
  documentId:string
  chapterId?:string
  kind:'screenplay'|'variant'|'annotation'|'prose'|'work'|'story'|'structure'
  tool?:StoryTool
  location?:StoryLocation
  data?:StoryInitialData
  rows?:WorkSummary[]
  structure?:StructureView
  target:Target
}
function record<T extends {id:string;revision?:number;archived?:boolean}>(target:Target,row:T|undefined):T {
  if (!row || row.id !== target.id || row.archived || row.revision !== undefined && row.revision !== target.revision)
    throw new Error('目标已变化、隐藏或归档，请重新搜索。')
  return row
}
function text(target:Target,fields:Record<string,string>) {
  const span = target.selection
  if (!span) return
  const {field,start,end} = span
  if (!Object.hasOwn(fields, field) || typeof fields[field] !== 'string')
    throw new Error('此字段尚未支持精确定位。请查看上下文或选择已支持的引用。')
  if (!Number.isSafeInteger(start) || !Number.isSafeInteger(end) || start < 0 ||
      end <= start || end - start !== span.text.length || editorText(fields[field]).slice(start,end) !== span.text)
    throw new Error('命中文字已变化，请重新搜索。')
}
export function pointer(key:string){return key.replace(/~/g,'~0').replace(/\//g,'~1')}
export async function prepareLocation(project:Project,target:Target,sourceDocument:string):Promise<PreparedLocation>{
 if(project.id!==target.projectId)throw new Error('当前项目已变化。')
 if (target.kind === 'comment') {
   const work = project.works.find(w => w.id === target.context.workId && w.documentId === target.context.documentId)
   if (!work || work.revision !== target.context.documentRevision)
     throw new Error('标记所属文稿已变化或无法读取，请重新搜索。')
   const [{ annotationApi }, { annotationLocation }] = await Promise.all([
     import('../reader/annotationApi'), import('./annotationLocation'),
   ])
   const rows = await annotationApi.list({ projectId: project.id, workId: work.id,
     documentId: work.documentId, expectedRevision: work.revision })
   const annotation = annotationLocation(project.id, work, target, rows)
   const row = rows.find(r => r.id === annotation.initial.selectedId)!
   text(target, { body: row.body, quote: row.quote })
   return { kind: 'annotation', documentId: work.documentId, chapterId: annotation.chapterId, annotation, target }
 }
 if (target.kind === 'contentVariant') {
   const workId = target.context.workId
   if (!workId || target.id !== target.context.variantId || !target.context.nodeId)
     throw new Error('变体的作品或节点信息不完整，请重新搜索。')
   const work = project.works.find(w => w.id === workId && w.documentId === sourceDocument)
   const documentId = work?.documentId ??
     (await worksApi.list(project.id)).find(w => w.id === workId && !w.archived)?.documentId
   const destination = project.works.find(w => w.id === workId && w.documentId === documentId)
   if (!destination) throw new Error('此作品没有唯一可用的小说文稿，请先打开所需文稿再定位变体。')
   const [{ VariantStudio }, { variantLocation }] = await Promise.all([
     import('../variants/VariantStudio'), import('./variantLocation'),
   ])
   const catalog = await variantNative.list(project.id, workId)
   const preferredVariantId = variantLocation(project.id, target, catalog)
   return { kind: 'variant', documentId: destination.documentId, target,
     variant: { workId, title: destination.title, preferredVariantId, catalog, Editor: VariantStudio } }
 }
 if (target.kind === 'text' || target.kind === 'document' || target.kind === 'chapter') {
   const documentId = target.kind === 'document' ? target.id : target.context.documentId
   if (target.kind !== 'chapter' && documentId && project.scripts?.some(row => row.documentId === documentId)) {
     const [{ NativeScreenplay }, { screenplayLocation }] = await Promise.all([
       import('../screenplay/NativeScreenplay'), import('./screenplayLocation'),
     ])
     const snapshot = await openScreenplay(project.id, documentId)
     const location = screenplayLocation(project, target, snapshot)
     // The script owns its own save session. Keep the originating manuscript behind it.
     return { kind: 'screenplay', documentId: sourceDocument, target, script: { snapshot, Editor: NativeScreenplay, location } }
   }
   const location = proseLocation(project, target)
   // A document title and a whole-document reference do not name a chapter.
   // Let the editor restore the last active one rather than forcing chapter 1.
   return { kind: 'prose', documentId: location.work.documentId,
     chapterId: target.kind === 'document' ? undefined : location.chapter.id, target }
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
  const data = await readEventGraph(project.id)
  const row = record(target, data.events.find(r => r.id === target.id))
  const fields:Record<string,string> = {title:row.title, description:row.description, category:row.eventCategory}
  row.narrativeFunctions.forEach((value, index) => { fields[`functions/${index}`] = value })
  text(target,fields)
  return {...base,kind:'story',tool:'events',location:{kind:target.kind,id:target.id,documentId:sourceDocument},data:{events:data}}
 }
 if(target.kind==='timeline'){
  const data = await readTimelineGraph(project.id)
  const row = record(target, data.timelines.find(r => r.id === target.id))
  if (row.worldId !== target.context.worldId || !data.worlds.some(world => world.id === row.worldId))
    throw new Error('时间线所属世界已变化，请重新搜索。')
  text(target,{title:row.name, description:row.description, timeModel:row.timeModel, timeModelLabel:models[row.timeModel]})
  return {...base,kind:'story',tool:'timelines',location:{kind:target.kind,id:target.id,documentId:sourceDocument},data:{timelines:data}}
 }
 if(target.kind==='storyNode'){
  const {prepareNodeSearch}=await import('../structure/prepareNodeSearch')
  return {...base,kind:'structure',...await prepareNodeSearch(project,target,sourceDocument,record,text)}
 }
 throw new Error('此类型当前尚未支持精确定位。可查看上下文或选择已支持的引用；不会打开目录首页代替定位。')
}
