import {useEffect,useRef,useState} from 'react'
import {readAssetLibrary} from '../assets/api'
import {playbackError,readAssetPlayback} from '../assets/mediaPreview'
import {readAssetImage} from '../assets/preview'
import type {ReviewPin} from './review'

export type FrameState='loading'|'ready'|'unavailable'
type Preview={src:string;duration?:number;width?:number;height?:number}
const mediaLifetime=5*60*1000

export function ReviewMedia({projectId,entry,offset,playing,onFrame}:{
  projectId:string;entry:ReviewPin;offset:bigint;playing:boolean;onFrame:(state:FrameState)=>void
}) {
  const [preview,setPreview]=useState<Preview>()
  const [ready,setReady]=useState(false)
  const [error,setError]=useState('')
  const player=useRef<HTMLVideoElement>(null)
  const live=useRef(false)
  const blob=useRef<string|undefined>(undefined)
  const callback=useRef(onFrame)
  callback.current=onFrame
  const {assetId,versionId}=entry.pin
  const kind=entry.kind

  function release(){
    player.current?.pause()
    if(blob.current)URL.revokeObjectURL(blob.current)
    blob.current=undefined
  }
  function fail(reason:string){
    if(!live.current)return
    release()
    setPreview(undefined);setReady(false);setError(reason);callback.current('unavailable')
  }
  useEffect(()=>{
    let active=true,expiry:number|undefined
    live.current=true
    callback.current('loading')
    async function open(){
      if(kind==='image'){
        const image=await readAssetImage(projectId,assetId,versionId)
        if(active)setPreview(image)
      }else{
        const library=await readAssetLibrary(projectId)
        if(!active)return
        const file=library.versions.find(item=>item.assetId===assetId&&item.id===versionId)
        if(file?.mimeType!=='video/webm')throw Error('ASSET_FILE_MISSING')
        const video=await readAssetPlayback({projectId,assetId,versionId,libraryRevision:library.revision,
          mimeType:file.mimeType,sha256:file.sha256,fileSize:file.fileSize})
        if(!active)return
        blob.current=URL.createObjectURL(video.bytes)
        setPreview({src:blob.current,duration:video.duration,width:video.width??undefined,height:video.height??undefined})
        expiry=window.setTimeout(()=>fail('预览会话已结束，请重新核验。'),mediaLifetime)
      }
    }
    void open().catch(reason=>{if(active)fail(kind==='video'?playbackError(reason):'固定图片版本无法读取或校验。')})
    return ()=>{
      active=false
      live.current=false
      release()
      if(expiry!==undefined)window.clearTimeout(expiry)
    }
  },[projectId,assetId,versionId,kind])

  function loaded(){
    setReady(true)
    callback.current('ready')
  }
  useEffect(()=>{
    const video=player.current
    if(!video||!ready||preview?.duration===undefined)return
    const limit=Math.max(0,preview.duration-0.03)
    const desired=Math.min(limit,Number(offset)/1000)
    if(!playing||Math.abs(desired-video.currentTime)>0.18)video.currentTime=desired
    if(playing&&desired<limit){
      if(video.paused)void video.play().catch(()=>fail('当前播放器无法播放此固定版本。'))
    }else video.pause()
  },[offset,playing,preview,ready])

  if(error)return <p role="alert">{error}</p>
  if(!preview)return <p role="status">正在校验固定素材版本…</p>
  const name=entry.version?.title??'镜头素材'
  if(kind==='image')return <img src={preview.src} alt={name+' · 审片画面'} onLoad={loaded}
    onError={()=>fail('当前播放器无法解码此固定图片。')}/>
  return <video ref={player} src={preview.src} aria-label={name+' · 审片画面'} muted playsInline preload="auto"
    onLoadedData={()=>{
      const video=player.current
      if(!video||preview.duration===undefined||!Number.isFinite(video.duration)||
        Math.abs(video.duration-preview.duration)>0.35||video.videoWidth!==preview.width||video.videoHeight!==preview.height){
        fail('视频时长或尺寸与已校验素材不符。');return
      }
      loaded()
    }} onError={()=>fail('当前播放器无法解码此固定视频。')}/>
}
