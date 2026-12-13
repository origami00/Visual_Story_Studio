import { useState } from 'react'
import { Icon } from '../Icons'
import { updateCard, type Board, type BoardCard, type BoardGraph } from './model'

interface Props {board:Board; graph:BoardGraph; workId:string; selected:BoardCard|undefined; stored:boolean
  change:(board:Board)=>void; locked:boolean; remove:()=>void}
export function BoardInspector({board,graph,workId,selected:card,stored,change,locked,remove}:Props) {
  const [target,setTarget]=useState('')
  const other=board.cards.filter(c=>c.id!==card?.id)
  const chosen=other.find(c=>c.id===target)??other[0]
  const update=(patch:Partial<BoardCard>)=>{if(card)change(updateCard(board,card.id,patch))}
  return <aside className="bd-inspector" aria-label="故事板属性"><fieldset disabled={locked}>
    <legend><Icon name="layers" size={15}/>故事板属性</legend>
    <label>板名<input value={board.title} maxLength={150} onChange={e=>change({...board,title:e.target.value})}/></label>
    <div className="bd-fields"><label>用途<select aria-label="用途" value={board.boardType} onChange={e=>change({...board,boardType:e.target.value as Board['boardType']})}>
      <option value="storyboard">分镜故事板</option><option value="moodboard">视觉参考板</option></select></label>
      <label>归属<select aria-label="归属" value={board.workId?'work':'project'} disabled={stored || board.cards.some(c=>c.nodeId)} onChange={e=>change({...board,workId:e.target.value==='work'?workId:null})}>
        <option value="work">当前作品</option><option value="project">整个项目</option></select></label></div>
    </fieldset>
    {card && <fieldset data-entity-kind="boardCard" data-entity-id={card.id} disabled={locked}><legend><Icon name="film" size={15}/>卡片属性</legend>
      <label>卡片标题<input data-search-field="title" maxLength={150} value={card.display.title} onChange={e=>update({display:{...card.display,title:e.target.value}})}/></label>
      <label>{card.display.kind==='shot'?'镜头说明':'笔记内容'}<textarea data-search-field="description" aria-label={card.display.kind==='shot'?'镜头说明':'笔记内容'} rows={3} maxLength={20000} value={card.display.description}
        onChange={e=>update({display:{...card.display,description:e.target.value}})}/></label>
      <label>作品节点<select aria-label="作品节点" disabled={!board.workId} value={card.nodeId??''} onChange={e=>update({nodeId:e.target.value||null})}>
        <option value="">{board.workId?'无节点关联':'项目级画板'}</option>
        {card.nodeId && !graph.nodes.some(n=>n.id===card.nodeId) && <option value={card.nodeId}>原节点已停用</option>}
        {graph.nodes.map(n=><option key={n.id} value={n.id}>{n.title}</option>)}</select></label>
      <label>图片版本<select aria-label="图片版本" value={card.versionId??''} onChange={e=>{
        const img=graph.assets.find(i=>i.versionId===e.target.value)
        update({assetId:img?.assetId??null,versionId:img?.versionId??null})
      }}><option value="">无图片</option>
        {card.versionId && !graph.assets.some(v=>v.versionId===card.versionId) && <option value={card.versionId}>原版本不可用</option>}
        {graph.assets.map(v=><option key={v.versionId} value={v.versionId} disabled={v.availability!=='available'}>
          {v.title} · v{v.version}{v.availability!=='available'?'（不可用）':''}</option>)}</select></label>
      <details><summary>卡片位置与尺寸</summary><p>位置（{card.x}, {card.y}） · 在画布上用方向键移动卡片。</p>
        {([['width','宽度',120,1000],['height','高度',72,800]] as const).map(([key,label,min,max])=>
          <label key={key}>{label} · {card[key]} px<input type="range" aria-label={label} min={min} max={max} value={card[key]}
            onChange={e=>update({[key]:e.target.valueAsNumber})}/></label>)}</details>
      <button type="button" className="bd-delete" onClick={remove}><Icon name="trash" size={13}/>移除卡片</button>
    </fieldset>}
    {card && <fieldset data-entity-kind="boardCard" data-entity-id={card.id} disabled={locked}><legend><Icon name="link" size={15}/>画布连线</legend>
      {!!other.length && <div className="bd-connect"><label>连至卡片<select aria-label="连至卡片" value={chosen.id} onChange={e=>setTarget(e.target.value)}>
        {other.map(c=><option key={c.id} value={c.id}>{c.display.title}</option>)}</select></label>
        <button type="button" onClick={()=>change({...board,connections:[...board.connections,{id:crypto.randomUUID(),sourceId:card.id,
          targetId:chosen.id,label:'',connectionType:'cut'}]})}>添加连线</button></div>}
      {!other.length && <p>添加第二张卡片后可连接镜头。</p>}
      {board.connections.filter(edge=>edge.sourceId===card.id || edge.targetId===card.id).map(edge=>{
        const outgoing=edge.sourceId===card.id
        const end=board.cards.find(c=>c.id===(outgoing?edge.targetId:edge.sourceId))!
        const updateEdge=(patch:Partial<typeof edge>)=>change({...board,connections:board.connections.map(e=>e.id===edge.id?{...e,...patch}:e)})
        return <div key={edge.id} className="bd-edge"><strong>{outgoing?'连至':'来自'} · {end.display.title}</strong>
          <label>连线类别<select aria-label="连线类别" value={edge.connectionType} onChange={e=>updateEdge({connectionType:e.target.value})}>
            <option value="cut">转场</option><option value="continuity">连续动作</option><option value="reference">视觉呼应</option>
            {!['cut','continuity','reference'].includes(edge.connectionType) && <option>{edge.connectionType}</option>}</select></label>
          <label>连线标签<input value={edge.label} maxLength={150} onChange={e=>updateEdge({label:e.target.value})}/></label>
          <button type="button" className="bd-delete" onClick={()=>change({...board,connections:board.connections.filter(e=>e.id!==edge.id)})}>移除连线</button></div>
      })}
    </fieldset>}
  </aside>
}
