import { useState } from 'react'
import { StructureForm } from '../structure/StructureForm'
import type { CurveAction,CurveDefinition,CurveDefinitionData,CurveNode } from './curveApi'

export function DefinitionForm({templateId,definition,commit,close}:{templateId:string|null;definition?:CurveDefinition;commit:(action:CurveAction)=>Promise<void>;close:()=>void}) {
  const [data,setData]=useState<CurveDefinitionData>(()=>{
    if(definition){const {id:_id,revision:_revision,isSystem:_system,...data}=definition;return data}
    return {templateId,name:'戏剧张力',metricType:'dramatic_tension',description:'',scaleMin:0,scaleMax:10,aggregationMethod:'weighted_mean',direction:'higher',applicableLevelTypes:['container','terminal']}
  })
  const [minimum,setMinimum]=useState(String(data.scaleMin)),[maximum,setMaximum]=useState(String(data.scaleMax))
  const set=(patch:Partial<CurveDefinitionData>)=>setData(old=>({...old,...patch}))
  return <StructureForm title={definition?'编辑曲线指标':'创建曲线指标'} submit="保存指标" onDismiss={close} onSubmit={async()=>{
    const scaleMin=Number(minimum),scaleMax=Number(maximum)
    if(!minimum.trim()||!maximum.trim()||!Number.isFinite(scaleMin)||!Number.isFinite(scaleMax)||scaleMin>=scaleMax)throw new Error('下限和上限须为有限数值，且下限小于上限。')
    const value={...data,name:data.name.trim(),metricType:data.metricType.trim(),scaleMin,scaleMax}
    if(!value.name||!value.metricType||!value.applicableLevelTypes.length)throw new Error('请填写指标名称、度量标识和适用节点类型。')
    await commit(definition?{kind:'editDefinition',id:definition.id,expectedRevision:definition.revision,data:value}:{kind:'createDefinition',data:value})
  }}>
    <label>指标名称<input required value={data.name} onChange={e=>set({name:e.target.value})}/></label>
    <label>度量标识<input required value={data.metricType} onChange={e=>set({metricType:e.target.value})}/></label>
    <label>说明<textarea aria-label="指标说明" value={data.description} onChange={e=>set({description:e.target.value})}/></label>
    <div className="curve-form-pair"><label>尺度下限<input type="number" step="any" required value={minimum} onChange={e=>setMinimum(e.target.value)}/></label>
      <label>尺度上限<input type="number" step="any" required value={maximum} onChange={e=>setMaximum(e.target.value)}/></label></div>
    <label>指标作用域<select value={data.templateId??''} onChange={e=>set({templateId:e.target.value||null})}>
      <option value="">当前项目</option>{templateId&&<option value={templateId}>当前作品模板</option>}
    </select></label>
    <label>聚合方法<select value={data.aggregationMethod} onChange={e=>set({aggregationMethod:e.target.value as CurveDefinitionData['aggregationMethod']})}>
      <option value="weighted_mean">按节点权重平均</option><option value="mean">算术平均</option><option value="min">最低值</option><option value="max">最高值</option>
    </select></label>
    <label>指标解读<select value={data.direction} onChange={e=>set({direction:e.target.value as CurveDefinitionData['direction']})}>
      <option value="higher">高值表示指标更强</option><option value="lower">低值表示指标更强</option><option value="neutral">仅展示数值</option>
    </select></label>
    <p>适用采样类型</p>{(['container','terminal'] as const).map(type=><label className="structure-check" key={type}>
      <input type="checkbox" checked={data.applicableLevelTypes.includes(type)} onChange={e=>set({applicableLevelTypes:e.target.checked?[...data.applicableLevelTypes,type]:data.applicableLevelTypes.filter(t=>t!==type)})}/>
      {type==='container'?'容器节点':'终端节点'}</label>)}
    <p>已有评分的尺度变更须保留现有分值；更换度量请创建新指标。</p>
  </StructureForm>
}

export function SeriesForm({parent,definition,commit,close}:{parent:CurveNode;definition:CurveDefinition;commit:(action:CurveAction)=>Promise<void>;close:()=>void}) {
  const [name,setName]=useState('作者设计')
  return <StructureForm title="创建曲线系列" submit="创建系列" onDismiss={close} onSubmit={()=>commit({kind:'createSeries',parentNodeId:parent.id,definitionId:definition.id,name:name.trim()})}>
    <p>{parent.levelName} · {parent.title} / {definition.name}</p>
    <label>系列名称<input required value={name} onChange={e=>setName(e.target.value)}/></label>
    <p>此系列只采样该父节点的直接子节点，保留各节点自己的稳定身份。</p>
  </StructureForm>
}
