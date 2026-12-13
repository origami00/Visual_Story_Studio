import {useState} from 'react'
import {Icon} from '../Icons'
import {AssetImage} from '../assets/AssetImage'
import {imageFormats} from '../assets/preview'
import {availabilityName,statusLabels,type Brief,type Shot,type ShotGraph} from './model'

interface Props {projectId:string;graph:ShotGraph;shot:Shot;seconds:string;duration:(s:string)=>void;change:(s:Shot)=>void;locked:boolean}
const opticalFields:[keyof Brief,string,string][]=[
  ['shotSize','景别','如 全景、中近景'],['cameraAngle','机位与角度','如 平视、低机位'],
  ['movement','运镜','如 固定、跟拍'],['lens','镜头与焦段','如 35 mm']
]
export function ShotEditor({projectId,graph,shot,seconds,duration,change,locked}:Props) {
  const [version,setVersion]=useState('')
  const [role,setRole]=useState('画面参考')
  const chosen=graph.assets.find(a=>a.versionId===version && a.availability==='available')??graph.assets.find(a=>a.availability==='available')
  const addable=chosen && !shot.pins.some(p=>p.versionId===chosen.versionId && p.usageRole===role)
  function brief(key:keyof Brief,value:string){change({...shot,brief:{...shot.brief,[key]:value}})}
  return <div className="sh-editor">
    <fieldset disabled={locked}><legend>镜头信息</legend>
      <label>镜头名称<input maxLength={150} value={shot.title} onChange={e=>change({...shot,title:e.target.value})}/></label>
      <div className="sh-pair"><label>预计时长（秒）<input type="text" maxLength={24} inputMode="decimal" aria-label="预计时长（秒）"
        placeholder="待定" value={seconds} onChange={e=>duration(e.target.value)}/></label>
        <label>制作状态<select aria-label="制作状态" value={shot.productionStatus} onChange={e=>change({...shot,productionStatus:e.target.value as Shot['productionStatus']})}>
          {Object.entries(statusLabels).map(([key,s])=><option key={key} value={key}>{s}</option>)}</select></label></div>
      <label>镜头来源<select aria-label="镜头来源" value={shot.sourceType} onChange={e=>change({...shot,sourceType:e.target.value as Shot['sourceType'],
        nodeId:null,sourceItemId:null,sourceBoardId:null})}><option value="original">原创建镜</option>
        <option value="node">作品节点</option><option value="board">故事板分镜</option></select></label>
      {shot.sourceType==='board' && <label>来源分镜<select aria-label="来源分镜" value={shot.sourceItemId??''} onChange={e=>{
        const s=graph.sources.find(s=>s.active && s.itemId===e.target.value)
        change({...shot,sourceBoardId:s?.boardId??null,sourceItemId:s?.itemId??null,nodeId:s?.nodeId??null})
      }}><option value="">选择分镜卡片</option>{shot.sourceItemId && !graph.sources.some(s=>s.itemId===shot.sourceItemId) &&
        <option value={shot.sourceItemId}>原分镜已停用</option>}
        {graph.sources.map(s=><option key={s.itemId} value={s.itemId} disabled={!s.active}>{s.boardTitle} / {s.title}{s.active?'':'（已停用）'}</option>)}</select></label>}
      {shot.sourceType==='node' && <label>来源节点<select aria-label="来源节点" value={shot.nodeId??''}
        onChange={e=>change({...shot,nodeId:e.target.value||null})}><option value="">选择作品节点</option>
        {shot.nodeId && !graph.nodes.some(n=>n.id===shot.nodeId) && <option value={shot.nodeId}>原节点已停用</option>}
        {graph.nodes.map(n=><option key={n.id} value={n.id}>{n.title}</option>)}</select></label>}
    </fieldset>
    <fieldset disabled={locked}><legend>摄影与表演</legend><div className="sh-pair">
      {opticalFields.map(([key,label,hint])=><label key={key}>{label}<input value={shot.brief[key]} placeholder={hint} maxLength={100}
        onChange={e=>brief(key,e.target.value)}/></label>)}</div>
      {([['visual','画面内容',3],['dialogue','台词',3],['sound','声音与音乐',2],['notes','制作备注',2]] as const).map(([key,label,rows])=>
        <label key={key}>{label}<textarea aria-label={label} value={shot.brief[key]} rows={rows} maxLength={20000} onChange={e=>brief(key,e.target.value)}/></label>)}
    </fieldset>
    <fieldset disabled={locked}><legend>素材与版本</legend>
      {shot.pins.map((p,i)=>{
        const v=graph.assets.find(a=>a.assetId===p.assetId && a.versionId===p.versionId)
        return <div className="sh-pin" key={p.versionId+'-'+p.usageRole}>
          {v && imageFormats.includes(v.mimeType) && v.availability==='available'?<AssetImage thumbnail projectId={projectId} assetId={p.assetId} versionId={p.versionId}
            alt={v.title}/>:<Icon name="layers" size={20}/>}
          <div><strong>{v?v.title+' · v'+v.version:'原版本不可用'}</strong><small>{p.usageRole}{v && ' · '+availabilityName(v.availability)}</small></div>
          <button type="button" aria-label={'移除素材 · '+(v?.title??p.versionId)+' · '+p.usageRole}
            onClick={()=>change({...shot,pins:shot.pins.filter((_,index)=>index!==i)})}><Icon name="close" size={14}/></button></div>
      })}
      <div className="sh-pair"><label>可用素材版本<select aria-label="可用素材版本" value={chosen?.versionId??''} onChange={e=>setVersion(e.target.value)}>
        {!chosen && <option value="">暂无可用素材</option>}{graph.assets.map(a=><option key={a.versionId} value={a.versionId} disabled={a.availability!=='available'}>
          {a.title} · v{a.version}{a.availability!=='available'?' · '+availabilityName(a.availability):''}</option>)}</select></label>
        <label>素材用途<select aria-label="素材用途" value={role} onChange={e=>setRole(e.target.value)}>
          {['画面参考','分镜原画','声音参考','拍摄素材','剪辑成片'].map(v=><option key={v}>{v}</option>)}</select></label></div>
      <button type="button" className="sh-add-pin" disabled={!addable} onClick={()=>{if(chosen && addable)change({...shot,pins:[...shot.pins,
        {assetId:chosen.assetId,versionId:chosen.versionId,usageRole:role}]})}}><Icon name="link" size={14}/>绑定此版本</button>
    </fieldset>
  </div>
}
