import {FORMAT,readScale,scaleError,scaleFields,type Scale} from './scale'
import type {CalendarDefinition,CalendarRecord} from './types'

export function scaleSummary(s:Scale){
  return '以「'+s.axisName+'」为共同刻度。本历 '+s.localAnchor+' 对应 '+s.axisAnchor+
    '，本历每 '+s.localTicks+' 刻等于共同刻度 '+s.axisTicks+' 刻。'
}

type Props={calendar:CalendarDefinition;calendars:CalendarRecord[];disabled:boolean;
  description:string|null;set:(v:string)=>void}
export function ScaleFields({calendar,calendars,disabled,description,set}:Props){
  const draft=scaleFields(calendar.conversion)
  // Unknown JSON must never be rewritten by editing a simplified view.
  if(!draft&&description===null)return <small>自定义规则按原文保留，不自动换算。</small>
  const axes=new Map<string,{name:string;calendar:string}>()
  for(const c of calendars){
    if(c.id===calendar.id||c.status!=='active'||c.worldId!==null&&c.worldId!==calendar.worldId)continue
    const s=readScale(c)
    if(s&&!axes.has(s.axisId))axes.set(s.axisId,{name:s.axisName,calendar:c.name})
  }
  const shared=draft&&axes.get(draft.axisId)
  const update=(patch:Partial<Scale>)=>set(JSON.stringify({...draft,...patch}))
  function choose(value:string){
    const text=draft?.description??description??''
    if(value==='none'){
      set(text?JSON.stringify({description:text}):'{}')
      return
    }
    const axis=axes.get(value)
    if(!axis&&value!=='new')return
    const next:Scale={format:FORMAT,description:text,axisId:axis?value:crypto.randomUUID(),axisName:axis?.name??'',
      localAnchor:draft?.localAnchor??'0',axisAnchor:draft?.axisAnchor??'0',
      localTicks:draft?.localTicks??'1',axisTicks:draft?.axisTicks??'1'}
    set(JSON.stringify(next))
  }
  const error=draft&&scaleError(draft)
  return <section className="tl-scale-fields" aria-label="跨历法换算">
    <label>共同刻度<select aria-label="共同刻度" disabled={disabled} value={draft?.axisId??'none'} onChange={e=>choose(e.target.value)}>
      <option value="none">不做跨历法换算</option>
      <option value="new">新建共同刻度</option>
      {draft&&!shared&&<option value={draft.axisId}>{draft.axisName||'待命名'} · 本历法定义</option>}
      {Array.from(axes,([id,a])=><option key={id} value={id}>{a.name} · 沿用{a.calendar} · {id.slice(-6)}</option>)}
    </select></label>
    {draft&&<>
      <label>刻度名称<input aria-label="刻度名称" disabled={disabled||!!shared} value={draft.axisName}
        onChange={e=>update({axisName:e.target.value})} placeholder="如 自航海纪元起的日数"/></label>
      <div className="ev-field-pair">{([['localAnchor','本历基准'],['axisAnchor','共同基准'],['localTicks','本历步长'],['axisTicks','共同步长']] as const)
        .map(([key,title])=><label key={key}>{title}<input aria-label={title} disabled={disabled} type="text" inputMode="text" value={draft[key]}
          onChange={e=>update({[key]:e.target.value})}/></label>)}</div>
      <p role="status">{error||scaleSummary(draft)}</p>
      {shared&&shared.name!==draft.axisName&&<p>刻度名称有差异，无法与所选历法换算。请核对原文。</p>}
      <small>仅计算同一时间线上的确定坐标。保存前请核对基准与步长。设置时位后，原定义会锁定。</small>
      <label>换算说明<textarea aria-label="换算说明" disabled={disabled} rows={2} value={draft.description}
        onChange={e=>update({description:e.target.value})}/></label>
    </>}
  </section>
}
