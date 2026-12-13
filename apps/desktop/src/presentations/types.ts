import { invoke } from '@tauri-apps/api/core'
export interface Named {id:string;name:string;revision:number;archived:boolean}
export interface UsageNode extends Named {workId:string;levelId:string}
export interface PresentationFields {presentationType:string;viewpointCharacterId:string|null;revealOrder:number;isPrimary:boolean;description:string}
export interface Presentation extends PresentationFields {id:string;eventWorkLinkId:string;eventId:string;workId:string;nodeId:string;archived:boolean;revision:number;metadata:Record<string,unknown>}
export interface CastLink {id:string;characterWorkLinkId:string;characterId:string;workId:string;nodeId:string;description:string;archived:boolean;revision:number;metadata:Record<string,unknown>}
export interface IncidentFields {protagonistId:string;initialEquilibrium:string;disruption:string;newDesire:string;dramaticQuestion:string;initialObstacle:string;lifeChangeDescription:string}
export interface Incident extends IncidentFields {eventId:string;archived:boolean;revision:number;metadata:Record<string,unknown>}
/** A live project projection, deliberately separate from D02 history/snapshots. */
export interface UsageCatalog {available:boolean;projectId:string;snapshot:string;revision:number;works:Named[];nodes:UsageNode[];characters:Named[];events:Named[];
 eventWorkLinks:{id:string;eventId:string;workId:string;active:boolean}[];
 characterWorkLinks:{id:string;characterId:string;workId:string;name:string;revision:number;active:boolean}[];
 presentations:Presentation[];sceneCharacters:CastLink[];incidentProfiles:Incident[]}
export type UsageAction =
 | {kind:'createPresentation';eventWorkLinkId:string;nodeId:string;fields:PresentationFields}
 | {kind:'editPresentation';id:string;revision:number;fields:PresentationFields}
 | {kind:'archivePresentation'|'restorePresentation'|'archiveCharacterLink'|'restoreCharacterLink';id:string;revision:number}
 | {kind:'addCharacter';characterWorkLinkId:string;nodeId:string;description:string}
 | {kind:'editCharacterLink';id:string;revision:number;description:string}
 | {kind:'saveIncident';eventId:string;expectedRevision:number|null;fields:IncidentFields}
 | {kind:'archiveIncident'|'restoreIncident';eventId:string;revision:number}
export interface UsageRequest {projectId:string;documentId:string;expectedSnapshot:string;commandId:string;action:UsageAction}
export const storyUsage={
 read:(projectId:string,documentId:string)=>invoke<UsageCatalog>('read_story_usage',{projectId,documentId}),
 commit:(request:UsageRequest)=>invoke<{catalog:UsageCatalog;recordId:string}>('mutate_story_usage',{request}),
}
export const incidentLabels={initialEquilibrium:'初始平衡',disruption:'打破平衡',newDesire:'新的欲望',dramaticQuestion:'戏剧性问题',initialObstacle:'初始障碍',lifeChangeDescription:'生活变化'} as const
export function presentationFields(row?:Presentation):PresentationFields {return {presentationType:row?.presentationType??'现场',viewpointCharacterId:row?.viewpointCharacterId??null,revealOrder:row?.revealOrder??0,isPrimary:row?.isPrimary??false,description:row?.description??''}}
export function incidentFields(row?:Incident):IncidentFields {return {protagonistId:row?.protagonistId??'',initialEquilibrium:row?.initialEquilibrium??'',disruption:row?.disruption??'',newDesire:row?.newDesire??'',dramaticQuestion:row?.dramaticQuestion??'',initialObstacle:row?.initialObstacle??'',lifeChangeDescription:row?.lifeChangeDescription??''}}
