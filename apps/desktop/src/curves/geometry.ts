import type { CurveAnalysis,CurveNode } from './curveApi'

export function orderedCurveParents(nodes:readonly CurveNode[]) {
  const children=new Map<string|null,CurveNode[]>()
  for(const node of nodes){if(node.archived)continue;const list=children.get(node.parentId)??[];list.push(node);children.set(node.parentId,list)}
  for(const list of children.values())list.sort((a,b)=>a.order-b.order)
  const pending=[...(children.get(null)??[])].reverse(),result:CurveNode[]=[],seen=new Set<string>()
  while(pending.length){const node=pending.pop()!;if(seen.has(node.id))throw new Error('骨架节点重复或成环。');seen.add(node.id)
    if(node.allowChildren)result.push(node)
    pending.push(...[...(children.get(node.id)??[])].reverse())
  }
  return result
}

export function sampleX(index:number,count:number) {
  return count<2 ? 350 : 55+index*590/(count-1)
}
export function curveGeometry(analysis:CurveAnalysis,min:number,max:number) {
  if (!Number.isFinite(min)||!Number.isFinite(max)||min>=max) throw new Error('曲线尺度无效。')
  const points=analysis.samples.map((sample,index)=>{
    if (!sample.trusted||!sample.point) return null
    const value=sample.point.value
    if (!Number.isFinite(value)||value<min||value>max) throw new Error('评分超出曲线尺度。')
    const span=max-min
    const ratio=Number.isFinite(span)?(value-min)/span:(value/2-min/2)/(max/2-min/2)
    return {id:sample.nodeId,x:sampleX(index,analysis.samples.length),y:235-ratio*205,
      value,label:sample.title,locked:sample.point.locked,turning:sample.point.isTurningPoint}
  })
  const segments:NonNullable<typeof points[number]>[][]=[]
  let current:NonNullable<typeof points[number]>[]=[]
  for(const point of points){if(point)current.push(point);else if(current.length){segments.push(current);current=[]}}
  if(current.length)segments.push(current)
  return {points,segments}
}
export function curveNumber(value:number|null|undefined) {
  return value==null||!Number.isFinite(value)?'—':new Intl.NumberFormat('zh-CN',Math.abs(value)>=1e9||(value!==0&&Math.abs(value)<.001)?{notation:'scientific',maximumFractionDigits:3}:{maximumFractionDigits:3}).format(value)
}
