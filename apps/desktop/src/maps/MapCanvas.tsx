import { useEffect, useLayoutEffect, useRef, useState, type PointerEvent } from 'react'
import { Icon } from '../Icons'
import type { AssetPreview } from '../assets/api'
import type { Geometry, Marker, Vertex } from './api'
import './maps.css'

interface Props {
  label: string
  image?: AssetPreview
  unavailable?: boolean
  retryImage?: () => void
  markers: readonly Marker[]
  selected?: string
  colors?: Readonly<Record<string, {stroke: string; fill: string; dashed?: boolean}>>
  pending?: {geometryKind:Geometry; vertices: readonly Vertex[]}
  focusAt?: {point:Vertex; label:string}
  anchors?: readonly Vertex[]
  onPoint?: (point: Vertex) => void
  compact?: boolean
}
type View = { zoom:number; x:number; y:number }
const reset = { zoom:1, x:0, y:0 }

export function MapCanvas({ label, image, unavailable, retryImage, markers, selected, colors, pending, focusAt, anchors=[], onPoint, compact }: Props) {
  const root = useRef<HTMLDivElement>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const drag = useRef<{id:number; x:number; y:number; view:View} | undefined>(undefined)
  const [panning, pan] = useState(false)
  const [size, measure] = useState({ width:0, height:0 })
  const [view, setView] = useState<View>(reset)
  const [decodeError, setDecodeError] = useState(false)
  const pixelSize = image ? Math.max(0, Math.min((size.width - 18)/image.width,(size.height - 18)/image.height)) : 0
  const width = (image?.width ?? 0)*pixelSize*view.zoom, height = (image?.height ?? 0)*pixelSize*view.zoom
  const left = (size.width - width)/2 + view.x, top = (size.height - height)/2 + view.y

  useLayoutEffect(() => {
    const box = root.current!
    const update = () => {
      const {clientWidth:width,clientHeight:height}=box
      measure(size=>size.width===width&&size.height===height?size:{width,height})
    }
    update()
    const observer = new ResizeObserver(update)
    observer.observe(box)
    return () => observer.disconnect()
  }, [])
  useEffect(() => { setView(reset); setDecodeError(false) }, [image?.versionId])
  useLayoutEffect(()=>{
    if(!focusAt||!image||!pixelSize)return
    const [x,y]=focusAt.point
    setView(view=>{
      const zoom=Math.max(2,view.zoom)
      return {zoom,x:(.5-x)*image.width*pixelSize*zoom,y:(.5-y)*image.height*pixelSize*zoom}
    })
  },[focusAt,image,pixelSize])
  useEffect(() => {
    const scene = canvas.current
    if (!scene || !image || decodeError) return
    const ratio = Math.min(devicePixelRatio || 1, 2, 4096/Math.max(1,size.width,size.height))
    scene.width = Math.ceil(size.width*ratio)
    scene.height = Math.ceil(size.height*ratio)
    const context = scene.getContext('2d')
    if (!context) return
    context.scale(ratio,ratio)
    const xy = ([x,y]:Vertex) => [left + x*width,top + y*height] as const
    const occupied: {left:number;top:number;right:number;bottom:number}[] = []
    function draw(vertices:readonly Vertex[], kind:Geometry, active:boolean, name?:string, paint?:{stroke:string;fill:string;dashed?:boolean}) {
      if (!context || !vertices.length) return
      context.lineWidth = active ? 3 : 2
      context.setLineDash((active && !name) || paint?.dashed ? [5,3] : [])
      context.strokeStyle = active ? '#ffe998' : paint?.stroke ?? '#85f3df'
      context.fillStyle = kind==='area' ? paint?.fill ?? 'rgba(53, 222, 186, .23)' : context.strokeStyle
      context.beginPath()
      if (kind==='point') {
        const [x,y]=xy(vertices[0])
        context.arc(x,y,active?6:5,0,2*Math.PI)
        context.fill()
        context.strokeStyle='#183a37'
        context.stroke()
      } else {
        vertices.forEach((point,i) => {
          const [x,y]=xy(point)
          if (i===0) context.moveTo(x,y)
          else context.lineTo(x,y)
        })
        if (kind==='area' && vertices.length>2) { context.closePath(); context.fill() }
        context.stroke()
      }
      if (name) {
        const [x,y] = xy(vertices[0])
        context.font = '13px "Microsoft YaHei UI", sans-serif'
        if (x<0 || x>size.width || y<0 || y>size.height) return
        const available=Math.min(230,size.width-12)
        const label = name.length>45 ? name.slice(0,42)+'…' : name
        const w = Math.min(available-9,context.measureText(label).width)+9
        const left=Math.max(3,Math.min(x+7,size.width-w-3))
        const top=[y-9,y+12,y-30,y+33].find(top=>top>=0 && top+19<size.height &&
          occupied.every(box=>left+w<box.left || left>box.right || top+19<box.top || top>box.bottom))
        if(top===undefined) return
        occupied.push({left,top,right:left+w,bottom:top+19})
        context.fillStyle='rgba(15, 32, 34, .9)'
        context.fillRect(left,top,w,19)
        context.fillStyle='#f1f9f3'
        context.fillText(label,left+4,top+14,w-9)
      }
    }
    for (const marker of markers) if (!marker.archived) draw(marker.vertices,marker.geometryKind,marker.id===selected,marker.name,colors?.[marker.id])
    if (pending) draw(pending.vertices,pending.geometryKind,true)
    anchors.forEach((point,i)=>draw([point],'point',true,String(i+1)))
    if(focusAt)draw([focusAt.point],'point',true,focusAt.label)
  },[image,decodeError,size,left,top,width,height,markers,selected,colors,pending,anchors,focusAt])

  function zoom(factor:number, x=size.width/2, y=size.height/2) {
    setView(old=>{
      const next = Math.max(.3,Math.min(16,old.zoom*factor))
      const scale = next/old.zoom
      return { zoom:next, x:(old.x+size.width/2-x)*scale+x-size.width/2,
        y:(old.y+size.height/2-y)*scale+y-size.height/2 }
    })
  }
  const zoomRef = useRef(zoom)
  useLayoutEffect(()=>{zoomRef.current=zoom},[zoom])
  useEffect(()=>{
    const box=root.current!
    function wheel(event:WheelEvent) {
      if (!image) return
      event.preventDefault()
      const rect=box.getBoundingClientRect()
      zoomRef.current(Math.exp(Math.max(-500,Math.min(500,-event.deltaY))*.0015),event.clientX-rect.left,event.clientY-rect.top)
    }
    box.addEventListener('wheel',wheel,{passive:false})
    return ()=>box.removeEventListener('wheel',wheel)
  },[image])
  function down(event:PointerEvent<HTMLDivElement>) {
    if (!image || decodeError || event.button>1 || (event.target as Element).closest('button')) return
    if (onPoint && event.button===0 && !event.shiftKey) {
      const bounds=event.currentTarget.getBoundingClientRect()
      const x=(event.clientX-bounds.left-left)/width, y=(event.clientY-bounds.top-top)/height
      if (x>=0 && x<=1 && y>=0 && y<=1) onPoint([+x.toFixed(7),+y.toFixed(7)])
      return
    }
    event.preventDefault()
    event.currentTarget.setPointerCapture(event.pointerId)
    drag.current={id:event.pointerId,x:event.clientX,y:event.clientY,view}
    pan(true)
  }
  function move(event:PointerEvent<HTMLDivElement>) {
    const start=drag.current
    if (start?.id!==event.pointerId) return
    setView({...start.view,x:start.view.x+event.clientX-start.x,y:start.view.y+event.clientY-start.y})
  }
  function stop(){drag.current=undefined;pan(false)}

  return <div className={'map-canvas'+(compact?' compact':'')} ref={root} role="group" aria-label={label} tabIndex={0}
    data-mode={panning?'drag':onPoint?'draw':'pan'} onPointerDown={down} onPointerMove={move}
    onLostPointerCapture={stop} onPointerUp={stop} onPointerCancel={stop}
    onKeyDown={event=>{
      if (!image || event.target!==event.currentTarget || event.nativeEvent.isComposing) return
      if (event.key==='+' || event.key==='=') zoom(1.25)
      else if (event.key==='-') zoom(.8)
      else if (event.key==='0') setView(reset)
      else if (['ArrowLeft','ArrowRight','ArrowUp','ArrowDown'].includes(event.key)) {
        const dir=event.key
        setView(v=>({...v,x:v.x+(dir==='ArrowLeft'?35:dir==='ArrowRight'?-35:0),y:v.y+(dir==='ArrowUp'?35:dir==='ArrowDown'?-35:0)}))
      } else return
      event.preventDefault()
    }}>
    {image && !decodeError && <>
      <img src={image.src} alt={label} draggable={false} onError={()=>setDecodeError(true)} style={{left,top,width,height}}/>
      <canvas ref={canvas} aria-hidden="true"/>
    </>}
    {(!image || decodeError) && <div className="map-placeholder" role={unavailable||decodeError?'alert':'status'}>
      <Icon name="image" size={26}/>
      {unavailable||decodeError ? <>此版本图片暂不可读。{retryImage && <button type="button" onClick={()=>{setDecodeError(false);retryImage()}}>重试图片</button>}</>
        : '正在读取固定图片版本…'}
    </div>}
    {image && !decodeError && !compact && <div className="map-zoom" role="group" aria-label="地图缩放">
      <button type="button" aria-label="缩小地图" onClick={()=>zoom(.8)}><Icon name="minus" size={14}/></button>
      <span>{Math.round(view.zoom*100)}%</span>
      <button type="button" aria-label="放大地图" onClick={()=>zoom(1.25)}><Icon name="plus" size={14}/></button>
      <button type="button" aria-label="适应地图" onClick={()=>setView(reset)}><Icon name="fit" size={14}/></button>
    </div>}
  </div>
}
