import { useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { Icon } from '../Icons'
import type { Vertex } from '../maps/api'
import { featureNames,featureTypeList,geometry,type AtlasData,type FeatureFields,type FeatureType } from './api'

interface Props {
  data:AtlasData
  fields:FeatureFields
  vertex:number
  onVertex:(index:number)=>void
  onGeometry:(vertices:Vertex[],selected:number)=>void
  coordinatesPending:boolean
  previewPending:boolean
  onPending:(pending:boolean)=>void
  children:ReactNode
  disabled:boolean
  saving:boolean
  onChange:(fields:FeatureFields)=>void
  onSave:()=>void
  onCancel:()=>void
}
function VertexInput({point,onSet,disabled,index,onPending}:{onPending:(pending:boolean)=>void;point?:Vertex;onSet:(point:Vertex)=>void;disabled:boolean;index:number}) {
  const [x,horizontal]=useState(point?.[0]?.toString()??'')
  const [y,vertical]=useState(point?.[1]?.toString()??'')
  const originalX=point?.[0]?.toString()??'',originalY=point?.[1]?.toString()??''
  const changed=x!==originalX||y!==originalY
  useLayoutEffect(()=>{onPending(changed);return ()=>onPending(false)},[changed,onPending])
  const valid=x.trim()&&y.trim()&&[Number(x),Number(y)].every(n=>Number.isFinite(n)&&n>=0&&n<=1)
  return <div className="map-coordinate-input">
    <label>X<input aria-label="顶点 X" value={x} min="0" max="1" step="any" type="number" disabled={disabled}
      onChange={e=>horizontal(e.target.value)}/></label>
    <label>Y<input aria-label="顶点 Y" value={y} min="0" max="1" step="any" type="number" disabled={disabled}
      onChange={e=>vertical(e.target.value)}/></label>
    <button type="button" disabled={disabled||!valid} onClick={()=>{
      onSet([Number(x),Number(y)])
      if(index<0){horizontal('');vertical('')}else{horizontal(String(Number(x)));vertical(String(Number(y)))}
    }}>{index<0?'添加顶点':'调整顶点'}</button>
    {changed&&<button type="button" disabled={disabled} onClick={()=>{horizontal(originalX);vertical(originalY)}}>放弃未应用坐标</button>}
  </div>
}

export function FeatureEditor({data,fields,vertex,onVertex,onGeometry,coordinatesPending,previewPending,onPending,disabled,saving,onChange,onSave,onCancel,children}:Props) {
  const composing=useRef(false)
  const required=geometry(fields.featureType)==='area'?3:2
  const valid=!!fields.name.trim()&&fields.vertices.length>=required
  function changeVertices(point:Vertex) {
    if(vertex>=0) onGeometry(fields.vertices.map((item,i)=>i===vertex?point:item),vertex)
    else if(fields.vertices.length<512) onGeometry([...fields.vertices,point],-1)
  }
  return <form className="map-marker-form atlas-editor" aria-label="编辑地理对象"
    onCompositionStart={()=>{composing.current=true}} onCompositionEnd={()=>{composing.current=false}}
    onSubmit={event=>{event.preventDefault();if(valid&&!disabled&&!coordinatesPending&&!previewPending&&!composing.current)onSave()}}
    onKeyDown={event=>{
      if(!event.ctrlKey||event.code!=='KeyS')return
      event.stopPropagation();event.preventDefault()
      if(!event.repeat&&!event.nativeEvent.isComposing&&!composing.current&&!disabled) event.currentTarget.requestSubmit()
    }}>
    <h2>{featureNames[fields.featureType]}编辑</h2>
    <label>对象名称<input aria-label="地理对象名称" value={fields.name} maxLength={200} readOnly={disabled}
      onChange={e=>onChange({...fields,name:e.target.value})}/></label>
    <label>类型<select aria-label="地理类型" value={fields.featureType} disabled={disabled}
      onChange={e=>onChange({...fields,featureType:e.target.value as FeatureType})}>
      {featureTypeList.map(type=><option key={type} value={type}>{featureNames[type]}</option>)}
    </select></label>
    <label>设定关联<select aria-label="地理设定关联" value={fields.loreEntityId??''} disabled={disabled}
      onChange={e=>onChange({...fields,loreEntityId:e.target.value||null})}>
      <option value="">不关联</option>
      {data.lore.map(lore=><option key={lore.id} value={lore.id} disabled={lore.archived}>{lore.name}</option>)}
    </select></label>
    <label>说明<textarea aria-label="地理对象说明" value={fields.description} rows={2} readOnly={disabled}
      onChange={e=>onChange({...fields,description:e.target.value})}/></label>
    <div className="atlas-vertices" aria-label="地理顶点">
      <button type="button" aria-pressed={vertex<0} disabled={disabled||coordinatesPending} onClick={()=>onVertex(-1)}>添加顺序顶点</button>
      {fields.vertices.map(([x,y],i)=><div key={i}>
        <button type="button" aria-pressed={vertex===i} disabled={disabled||coordinatesPending} aria-label={'选择顶点 '+(i+1)} onClick={()=>onVertex(i)}>
          {i+1} · {x.toFixed(4)}, {y.toFixed(4)}
        </button>
        <button type="button" aria-label={'移除顶点 '+(i+1)} disabled={disabled||coordinatesPending} onClick={()=>{
          onGeometry(fields.vertices.filter((_,j)=>i!==j),-1)
        }}><Icon name="close" size={13}/></button>
      </div>)}
    </div>
    <small>{vertex<0?'在图面点选或输入坐标，增加一个顶点。':'在图面点选或输入坐标，移动选中顶点。'}</small>
    <VertexInput key={JSON.stringify([vertex,fields.vertices[vertex]])} point={fields.vertices[vertex]} index={vertex}
      onSet={changeVertices} disabled={disabled} onPending={onPending}/>
    {children}
    <div className="map-form-actions">
      <button type="button" disabled={saving} onClick={onCancel}>放弃编辑</button>
      <button className="map-primary" type="submit" disabled={!valid||disabled||coordinatesPending||previewPending}>保存地理对象</button>
    </div>
  </form>
}
