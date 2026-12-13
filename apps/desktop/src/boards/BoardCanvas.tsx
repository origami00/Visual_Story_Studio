import { useRef, useState, type KeyboardEvent, type PointerEvent } from 'react'
import { Icon } from '../Icons'
import { AssetImage } from '../assets/AssetImage'
import { position, updateCard, type Board, type BoardCard, type BoardView } from './model'

interface Props {
  projectId:string; board:Board; active:string; select:(id:string)=>void
  change:(board:Board)=>void; locked:boolean; moving:(active:boolean)=>void
}
interface Gesture { pointer:number; startX:number; startY:number; id:string|null; dx:number; dy:number }

export function CardFace({projectId,card,index}:{projectId:string;card:BoardCard;index:number}) {
  return <><span className="bd-frame">{card.assetId && card.versionId?
    <AssetImage projectId={projectId} assetId={card.assetId} versionId={card.versionId} thumbnail alt={card.display.title}/>:
    <span className={'bd-blank '+card.display.kind}><Icon name={card.display.kind==='shot'?'film':'pen'} size={21}/>
      {card.display.description && <span>{card.display.description}</span>}</span>}</span>
    <span className="bd-caption"><small>{String(index+1).padStart(2,'0')}</small><strong>{card.display.title||'未命名卡片'}</strong>
      {card.nodeId && <Icon name="link" size={12}/>}</span></>
}

export function BoardCanvas({projectId,board,active,select,change,locked,moving}:Props) {
  const frame=useRef<HTMLDivElement>(null)
  const gesture=useRef<Gesture|null>(null)
  const [visual,setVisual]=useState<Gesture|null>(null)
  const {view}=board
  const scale=view.zoom/100
  const displayedCards=board.cards.map(c=>visual?.id===c.id?{...c,x:position(c.x+visual.dx/scale),y:position(c.y+visual.dy/scale)}:c)
  const cards=new Map(displayedCards.map(c=>[c.id,c]))
  const pan=visual && !visual.id?{x:position(view.x+visual.dx),y:position(view.y+visual.dy)}:view
  function start(e:PointerEvent<HTMLDivElement>,id:string|null) {
    if(locked || e.button!==0 || gesture.current)return
    if(id)select(id)
    const g={pointer:e.pointerId,startX:e.clientX,startY:e.clientY,id,dx:0,dy:0}
    gesture.current=g
    e.currentTarget.setPointerCapture(e.pointerId)
    moving(true)
  }
  function move(e:PointerEvent<HTMLDivElement>) {
    const g=gesture.current
    if(!g || g.pointer!==e.pointerId)return
    const next={...g,dx:e.clientX-g.startX,dy:e.clientY-g.startY}
    gesture.current=next
    setVisual(next)
  }
  function finish(e:PointerEvent<HTMLDivElement>,commit:boolean) {
    const g=gesture.current
    if(!g || g.pointer!==e.pointerId)return
    gesture.current=null;setVisual(null);moving(false)
    if(!commit || locked)return
    const dx=e.clientX-g.startX,dy=e.clientY-g.startY
    if(Math.abs(dx)+Math.abs(dy)<3)return
    if(g.id) {
      const c=board.cards.find(c=>c.id===g.id)
      if(c)change(updateCard(board,c.id,{x:position(c.x+dx/scale),y:position(c.y+dy/scale)}))
    }else change({...board,view:{...view,x:position(view.x+dx),y:position(view.y+dy)}})
  }
  function applyView(next:BoardView){if(!locked)change({...board,view:next})}
  function fit() {
    if(!board.cards.length || !frame.current){applyView({x:30,y:28,zoom:100});return}
    const left=Math.min(...board.cards.map(c=>c.x)),top=Math.min(...board.cards.map(c=>c.y))
    const right=Math.max(...board.cards.map(c=>c.x+c.width)),bottom=Math.max(...board.cards.map(c=>c.y+c.height))
    const zoom=Math.max(25,Math.min(200,Math.floor(100*Math.min((frame.current.clientWidth-64)/(right-left),(frame.current.clientHeight-64)/(bottom-top)))))
    applyView({zoom,x:position((frame.current.clientWidth-(right-left)*zoom/100)/2-left*zoom/100),
      y:position((frame.current.clientHeight-(bottom-top)*zoom/100)/2-top*zoom/100)})
  }
  function key(e:KeyboardEvent,id?:string) {
    if(locked || e.nativeEvent.isComposing || !['ArrowLeft','ArrowRight','ArrowUp','ArrowDown'].includes(e.key))return
    e.preventDefault();e.stopPropagation()
    const step=e.shiftKey?32:8
    const dx=e.key==='ArrowLeft'?-step:e.key==='ArrowRight'?step:0
    const dy=e.key==='ArrowUp'?-step:e.key==='ArrowDown'?step:0
    if(id){const c=cards.get(id)!;change(updateCard(board,id,{x:position(c.x+dx),y:position(c.y+dy)}))}
    else applyView({...view,x:position(view.x+dx),y:position(view.y+dy)})
  }
  return <section className="bd-canvas-area" aria-label="故事板画布">
    <div className="bd-viewport" role="region" aria-label="画布平移" tabIndex={0} ref={frame}
      onKeyDown={e=>key(e)} onPointerDown={e=>{
        const card=(e.target as Element).closest<HTMLElement>('[data-card]')
        start(e,card?.dataset.card??null)
      }} onPointerMove={move} onPointerUp={e=>finish(e,true)} onPointerCancel={e=>finish(e,false)}
      onLostPointerCapture={e=>finish(e,false)}>
      <div className="bd-plane" style={{transform:'translate('+pan.x+'px,'+pan.y+'px) scale('+scale+')'}}>
        <svg className="bd-lines" aria-label="卡片连线"><defs><marker id="bd-end" viewBox="0 0 10 10" refX="8" refY="5"
          markerWidth="6" markerHeight="6" orient="auto-start-reverse"><path d="M0 0 L10 5 L0 10 z"/></marker></defs>
          {board.connections.map(e=>{
            const a=cards.get(e.sourceId)!,b=cards.get(e.targetId)!
            const forward=b.x+b.width/2>=a.x+a.width/2
            const x1=forward?a.x+a.width:a.x, x2=forward?b.x:b.x+b.width,y1=a.y+a.height/2,y2=b.y+b.height/2
            const curv=(forward?1:-1)*Math.max(32,Math.abs(x2-x1)/2)
            return <g key={e.id}><path d={'M '+x1+' '+y1+' C '+(x1+curv)+' '+y1+' '+(x2-curv)+' '+y2+' '+x2+' '+y2}
              markerEnd="url(#bd-end)"/>{e.label && <text x={(x1+x2)/2} y={(y1+y2)/2-7}>{e.label}</text>}</g>
          })}</svg>
        {displayedCards.map((c,i)=><button type="button" key={c.id} data-card={c.id} className="bd-canvas-card"
          style={{left:c.x,top:c.y,width:c.width,height:c.height}} aria-pressed={active===c.id}
          aria-label={'画布卡片 · '+c.display.title} onClick={()=>select(c.id)} onFocus={()=>select(c.id)} onKeyDown={e=>key(e,c.id)}>
          <CardFace projectId={projectId} card={c} index={i}/></button>)}
      </div>
      {!board.cards.length && <div className="bd-empty"><Icon name="film" size={31}/><strong>画布为空</strong><p>添加分镜或笔记后，可拖动卡片安排画面。</p></div>}
    </div>
    <div className="bd-camera" role="group" aria-label="画布视图">
      <button type="button" aria-label="缩小画布" disabled={locked || view.zoom<=25} onClick={()=>applyView({...view,zoom:Math.max(25,view.zoom-25)})}><Icon name="minus"/></button>
      <output aria-label="缩放比例">{view.zoom}%</output>
      <button type="button" aria-label="放大画布" disabled={locked || view.zoom>=200} onClick={()=>applyView({...view,zoom:Math.min(200,view.zoom+25)})}><Icon name="plus"/></button>
      <button type="button" disabled={locked} onClick={fit}><Icon name="fit"/>适应画布</button>
    </div>
  </section>
}
