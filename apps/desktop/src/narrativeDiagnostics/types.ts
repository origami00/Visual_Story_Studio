import {invoke} from '@tauri-apps/api/core'
export interface DiagnosticLocation {kind:'node'|'clue'|'event'|'characterArc'|'stateChange'|'curveSeries'|'curvePoint'|'eventPresentation'|'sceneCharacter'|'incitingIncident';id:string;projectId:string;workId:string;archived:boolean;nodeId?:string;clueId?:string;eventId?:string;characterId?:string;seriesId?:string}
export interface DiagnosticEvidence {key:string;label:string;facts:string[];location:DiagnosticLocation}
export interface DiagnosticFinding {id:string;rule:string;domain:'structure'|'events'|'arcs'|'curves'|'alignment';title:string;observation:string;question:string;evidence:DiagnosticEvidence[]}
export interface DiagnosticReport {projectId:string;documentId:string;workId:string;workTitle:string;ruleset:string;snapshot:string;checkedAt:number;sources:{domain:string;status:'ready'|'unavailable'|'invalid';message:string;records:number}[];summary:{label:string;value:number;meaning:string}[];findings:DiagnosticFinding[]}
export interface DiagnosticRecheck {projectId:string;documentId:string;workId:string;snapshot:string;findingId:string;targetKey:string}
export const narrativeDiagnostics={
 read:(projectId:string,documentId:string,workId:string)=>invoke<DiagnosticReport>('read_narrative_diagnostics',{projectId,documentId,workId}),
 recheck:(request:DiagnosticRecheck)=>invoke<{report:DiagnosticReport;status:'current'|'changed'|'resolved';location:DiagnosticLocation|null}>('recheck_narrative_diagnostic',{request}),
}
export const diagnosticDomains={structure:'骨架与伏笔',events:'事件与因果',arcs:'人物弧光',curves:'故事曲线',alignment:'呈现与出场'} as const
