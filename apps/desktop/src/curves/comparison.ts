import type {CurveDefinition,CurvePoint,CurveSample,CurveSeries,CurveView} from './curveApi'

export function scope(view:CurveView,projectId:string,workId:string,documentId?:string){
  if(view.projectId!==projectId||view.workId!==workId||documentId&&view.documentId!==documentId||!Number.isSafeInteger(view.revision)||view.revision<0||!Number.isSafeInteger(view.structureRevision)||view.structureRevision<1)throw Error('曲线对读身份或修订不一致。')
  return view
}
export function seriesAt(view:CurveView|undefined,parentId:string,id:string){return view?.series.find(s=>s.id===id&&s.parentNodeId===parentId)}
export function sampleAt(view:CurveView|undefined,series:CurveSeries|undefined,nodeId:string){return series&&view?.analysis.find(a=>a.seriesId===series.id)?.samples.find(s=>s.nodeId===nodeId)}
export function definitionAt(view:CurveView|undefined,series:CurveSeries|undefined){return series&&view?.definitions.find(d=>d.id===series.definitionId)}
export function comparisonNodes(current:CurveView,history:CurveView|undefined,parentId:string){
  const active=current.nodes.filter(n=>n.parentId===parentId&&!n.archived).sort((a,b)=>a.order-b.order)
  const seen=new Set(active.map(n=>n.id))
  return [...active,...(history?.nodes.filter(n=>n.parentId===parentId&&!n.archived&&!seen.has(n.id)).sort((a,b)=>a.order-b.order)??[])]
}
export function unavailable(view:CurveView,series:CurveSeries|undefined,nodeId:string){
  if(!series)return '此版本未登记该系列'
  const n=view.nodes.find(n=>n.id===nodeId)
  if(!n)return '此版本未包含该节点'
  if(n.archived)return '此版本节点已归档'
  if(n.parentId!==series.parentNodeId)return '此版本节点不属该父级'
  return '此版本不在直接采样序列'
}
type Provenance={sourceSeriesId:string;sourceRevision:number;definitionRevision:number;structureRevision:number}
function origin(value:unknown):Provenance|undefined{
  if(!value||typeof value!=='object')return
  const v=value as Record<string,unknown>
  if(typeof v.sourceSeriesId!=='string'||![v.sourceRevision,v.definitionRevision,v.structureRevision].every(n=>typeof n==='number'&&Number.isSafeInteger(n)&&n>0))return
  return v as Provenance
}
// Explain only disagreements visible in the native projection. Native trust is
// authoritative; this function never upgrades a candidate or calculates one.
export function candidateReasons(view:CurveView,point:CurvePoint){
  const p=origin(point.provenance)
  if(!p)return ['缺少可核对的来源记录']
  const series=view.series.find(s=>s.id===point.seriesId),source=view.series.find(s=>s.id===p.sourceSeriesId)
  if(!source)return ['来源系列已不可用']
  const definition=definitionAt(view,series),reasons:string[]=[]
  if(source.parentNodeId!==point.nodeId||source.definitionId!==series?.definitionId)reasons.push('来源父级或指标不一致')
  if(p.structureRevision!==view.structureRevision)reasons.push(`骨架修订 r${p.structureRevision} → r${view.structureRevision}`)
  if(p.sourceRevision!==source.revision)reasons.push(`来源系列修订 r${p.sourceRevision} → r${source.revision}`)
  if(p.definitionRevision!==definition?.revision)reasons.push(`指标定义修订 r${p.definitionRevision} → r${definition?.revision??'不可用'}`)
  const samples=view.analysis.find(a=>a.seriesId===source.id)?.samples
  if(!samples?.length||samples.some(s=>!s.point))reasons.push('来源系列存在未评分节点')
  if(samples?.some(s=>s.point&&!s.trusted))reasons.push('来源系列包含过期派生评分')
  return reasons.length?reasons:['原生来源校验未通过，输入摘要或其他来源事实已变化']
}
export function effectiveLabel(sample:CurveSample|undefined){
  if(!sample?.point)return '未评分'
  if(sample.point.sourceType==='derived')return sample.trusted?'可信派生':'过期派生（不参与数值比较）'
  return sample.point.sourceType==='imported'?'导入评分':'人工评分'
}
export function comparable(a:CurveDefinition|undefined,b:CurveDefinition|undefined){
  // A definition revision can change author-defined units without a dedicated
  // unit field. Do not infer comparability from equal names or numeric ranges.
  return !!a&&!!b&&a.id===b.id&&a.revision===b.revision&&JSON.stringify(a)===JSON.stringify(b)
}
export function differences(old:CurveSample|undefined,now:CurveSample|undefined,oldDefinition:CurveDefinition|undefined,newDefinition:CurveDefinition|undefined){
  const changes:string[]=[]
  if(old&&now&&(old.nodeId!==now.nodeId||old.point&&now.point&&old.point.seriesId!==now.point.seriesId))return {changes:['节点或系列身份不同，不计算数值差'],delta:null as number|null}
  if(!old&&!now)return {changes:['两次读取都无此采样'],delta:null as number|null}
  if(!old||!now)return {changes:[old?'当前采样序列中已移出':'当前采样序列中新增'],delta:null as number|null}
  if(old.title!==now.title)changes.push('节点标题已变更')
  if(old.order!==now.order)changes.push(`叙事次序 ${old.order+1} → ${now.order+1}`)
  const a=old.point,b=now.point
  if(!a||!b)changes.push(a?'当前评分已移除':b?'当前新增评分':'两次都未评分')
  else {
    if(a.value!==b.value)changes.push('有效评分数值已变更')
    if(a.sourceType!==b.sourceType)changes.push('评分来源已变更')
    if(a.locked!==b.locked)changes.push('人工锁定已变更')
    if(a.weight!==b.weight)changes.push('权重已变更')
    if(a.annotation!==b.annotation)changes.push('批注已变更')
    if(a.isTurningPoint!==b.isTurningPoint)changes.push('转折标记已变更')
    if(a.derivedValue!==b.derivedValue||old.candidateTrusted!==now.candidateTrusted||JSON.stringify(a.provenance)!==JSON.stringify(b.provenance))changes.push('自动候选或来源核验已变更')
    if(old.trusted!==now.trusted)changes.push('有效评分的可信状态已变更')
    if(a.id!==b.id)changes.push('评分记录已更换')
  }
  const same=comparable(oldDefinition,newDefinition)
  if(!same)changes.push('指标定义或版本不同，不计算数值差')
  if(!changes.length)changes.push('所列评分事实未变化')
  const delta=same&&a&&b&&old.trusted&&now.trusted?b.value-a.value:null
  if(delta!==null&&!Number.isFinite(delta))changes.push('差值超出有限数值范围，请分别查看原值')
  return {changes,delta:delta!==null&&Number.isFinite(delta)?delta:null}
}
