import { arcFields, eventName, timeName, transferName, type ValueInput } from './model'
import { valueTypes, type ArcEdit, type ArcGraph, type CharacterState } from './types'

type Opt={id:string;name:string}
function Select({label,value,options,change,disabled,empty}:{
  label:string;value:string|null;options:Opt[];change:(value:string)=>void;disabled?:boolean;empty?:string
}) {
  return <label>{label}<select aria-label={label} value={value??''} disabled={disabled} onChange={e=>change(e.target.value)}>
    {empty && <option value="">{empty}</option>}{options.map(o=><option key={o.id} value={o.id}>{o.name}</option>)}</select></label>
}
function Text({label,value,change,multi=false}:{
  label:string;value:string;change:(value:string)=>void;multi?:boolean
}){
  return <label>{label}{multi?<textarea aria-label={label} rows={3} value={value} onChange={e=>change(e.target.value)}/>:
    <input aria-label={label} value={value} onChange={e=>change(e.target.value)}/>}</label>
}
function TypedValue({label,kind,value,set}:{label:string;kind:CharacterState['valueType'];value:ValueInput;set:(input:ValueInput)=>void}){
  return <div className="arc-value-input"><div><strong>{label}</strong><label className="arc-unknown">
    <input type="checkbox" aria-label={label+'未知'} checked={value.unknown} onChange={e=>set({...value,unknown:e.target.checked})}/>未知</label></div>
    {!value.unknown && (kind==='boolean'? <Select label={label+'值'} value={value.text} options={[{id:'true',name:'是'},{id:'false',name:'否'}]}
      change={text=>set({...value,text})}/>:
      <label>{label}值<textarea aria-label={label+'值'} rows={kind==='array'||kind==='object'?4:2}
        className={kind==='string'?'':'arc-code'} value={value.text} placeholder={kind==='array'?'["线索"]':kind==='object'?'{"阶段": 1}':undefined}
        onChange={e=>set({...value,text:e.target.value})}/></label>)}
  </div>
}
export function ArcFields({draft,set,graph,before,after,setBefore,setAfter}:{
  draft:ArcEdit;set:(a:ArcEdit)=>void;graph:ArcGraph;before:ValueInput;after:ValueInput;
  setBefore:(value:ValueInput)=>void;setAfter:(value:ValueInput)=>void
}){
  if(draft.kind==='putState'){
    const state=draft.state,patch=(v:Partial<typeof state>)=>set({...draft,state:{...state,...v}})
    const used=graph.changes.some(c=>c.stateId===state.id)
    return <>
      <Text label="状态名称" value={state.stateName} change={stateName=>patch({stateName})}/>
      <div className="ev-field-pair"><Text label="状态类别" value={state.stateCategory} change={stateCategory=>patch({stateCategory})}/>
        <Select label="值类型" value={state.valueType} disabled={used} options={Object.entries(valueTypes).map(([id,name])=>({id,name}))}
          change={valueType=>patch({valueType:valueType as typeof state.valueType})}/></div>
      {used && <p className="ev-hint">已有变化事实使用此类型。新类型可另建状态。</p>}
      <Text label="状态说明" multi value={state.description} change={description=>patch({description})}/>
    </>
  }
  if(draft.kind==='putArc'){
    const arc=draft.arc
    return <>{arcFields.map(([key,label])=><Text key={key} label={label} value={arc[key]}
      multi={key!=='arcType'} change={value=>set({...draft,arc:{...arc,[key]:value}})}/>)}</>
  }
  const c=draft.change,patch=(v:Partial<typeof c>)=>set({...draft,change:{...c,...v}})
  const state=graph.states.find(s=>s.id===c.stateId)
  if(!state)return <p className="ev-error">当前项目中找不到状态定义。</p>
  const anchors=graph.eventTimes.filter(t=>t.eventId===c.eventId)
  const transfers=graph.transfers.filter(t=>t.triggerEventId===c.eventId && !!c.effectiveEventTimeId &&
    t.targetTimelineId===anchors.find(v=>v.id===c.effectiveEventTimeId)?.timelineId &&
    (!t.targetEventTimeId || t.targetEventTimeId===c.effectiveEventTimeId))
  return <>
    <div className="arc-state-label"><strong>{state.stateName}</strong><small>{state.stateCategory} · {valueTypes[state.valueType]}</small></div>
    <Select label="关联事件" value={c.eventId} options={graph.events.map(e=>({id:e.id,name:e.title}))}
      change={eventId=>patch({eventId,effectiveEventTimeId:null,transferId:null})}/>
    <div className="ev-field-pair">
      <TypedValue label="变化前" kind={state.valueType} value={before} set={setBefore}/>
      <TypedValue label="变化后" kind={state.valueType} value={after} set={setAfter}/></div>
    <Text label="变化说明" value={c.changeDescription} multi change={changeDescription=>patch({changeDescription})}/>
    <Select label="重要性" value={String(c.importance)} options={[1,2,3,4,5].map(n=>({id:String(n),name:n+' / 5'}))} change={v=>patch({importance:Number(v)})}/>
    <Select label="生效时间" value={c.effectiveEventTimeId} options={anchors.map(t=>({id:t.id,name:timeName(graph,t.id)}))}
      empty="尚未定位" change={id=>patch({effectiveEventTimeId:id||null,transferId:null})}/>
    <Select label="关联转移" value={c.transferId} disabled={!c.effectiveEventTimeId || !transfers.length}
      options={transfers.map(t=>({id:t.id,name:transferName(graph,t.id)}))} empty="无转移"
      change={id=>patch({transferId:id||null})}/>
    <p className="ev-hint">此项将追加到「{eventName(graph,c.eventId)}」的变化事实。保存后可追加后续变化。</p>
  </>
}
