import { invoke } from '@tauri-apps/api/core'

export interface CurveDefinitionData {
  templateId:string|null;name:string;metricType:string;description:string;scaleMin:number;scaleMax:number
  aggregationMethod:'mean'|'weighted_mean'|'min'|'max';direction:'higher'|'lower'|'neutral';applicableLevelTypes:('container'|'terminal')[]
}
export interface CurveDefinition extends CurveDefinitionData {id:string;revision:number;isSystem:boolean}
export interface CurveNode {id:string;parentId:string|null;templateId:string;levelId:string;levelName:string;levelIndex:number;nodeType:'container'|'terminal';allowChildren:boolean;title:string;order:number;archived:boolean;revision:number}
export interface CurveSeries {id:string;parentNodeId:string;definitionId:string;name:string;revision:number}
export interface CurvePoint {id:string;seriesId:string;nodeId:string;value:number;weight:number;sourceType:'manual'|'derived'|'imported';locked:boolean;annotation:string;isTurningPoint:boolean;revision:number;derivedValue:number|null;provenance:unknown}
export interface CurveSample {nodeId:string;title:string;order:number;point:CurvePoint|null;trusted:boolean;candidateTrusted:boolean;reason:string|null}
export interface CurveAnalysis {seriesId:string;samples:CurveSample[];total:number;scored:number;missing:number;stale:number;minimum:number|null;maximum:number|null;mean:number|null;first:number|null;last:number|null;delta:number|null}
export interface CurveView {
  projectId:string;documentId:string;workId:string;workTitle:string;templateId:string|null;revision:number;structureRevision:number
  nodes:CurveNode[];definitions:CurveDefinition[];series:CurveSeries[];points:CurvePoint[];analysis:CurveAnalysis[]
  history:{id:string;name:string;revision:number;createdAt:number}[]
}
export interface SampleInput {nodeId:string;value:number;weight:number;locked:boolean;annotation:string;isTurningPoint:boolean}
export type CurveAction =
  | {kind:'createDefinition';data:CurveDefinitionData}
  | {kind:'editDefinition';id:string;expectedRevision:number;data:CurveDefinitionData}
  | {kind:'createSeries';parentNodeId:string;definitionId:string;name:string}
  | {kind:'setPoints';seriesId:string;points:SampleInput[]}
  | {kind:'removePoint';seriesId:string;nodeId:string}
  | {kind:'aggregate';seriesId:string;sourceSeriesIds:string[]}

export const curveApi={
  read:(projectId:string,documentId:string,workId:string)=>invoke<CurveView>('read_curves',{projectId,documentId,workId}),
  edit:(projectId:string,documentId:string,workId:string,expectedRevision:number,expectedStructureRevision:number,commandId:string,action:CurveAction)=>
    invoke<CurveView>('mutate_curves',{request:{projectId,documentId,workId,expectedRevision,expectedStructureRevision,commandId,action}}),
  history:(projectId:string,documentId:string,workId:string,id:string)=>invoke<CurveView>('preview_curve_history',{projectId,documentId,workId,id}),
}

export function curveError(cause:unknown) {
  const error=cause instanceof Error?cause.message:String(cause)
  const known:Record<string,string>={
    REVISION_CONFLICT:'曲线或骨架已更新。请先保留当前输入，再放弃草稿并重新读取。',
    COMMAND_INVALID:'请核对指标尺度、评分、权重与采样节点。',TARGET_NOT_FOUND:'找不到当前作品内的原始曲线或节点，请重新读取。',
    MIGRATION_SQL_FAILED:'曲线未能写入，请核对项目权限、尺度范围与现有采样。当前输入仍保留。',
    MIGRATION_COMMIT_UNKNOWN:'暂时无法确认写入结果。保持当前输入重试会核对原命令收据。',
    IDEMPOTENCY_KEY_REUSED:'请求编号与原操作不一致，已停止写入，请保留输入。',HISTORY_INVALID:'曲线历史校验失败，请保留项目并核对备份。',
  }
  return known[error]??(/[\u3400-\u9fff]/u.test(error)?error:'无法连接曲线服务。当前输入仍保留。')
}
