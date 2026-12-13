import {useLayoutEffect, useRef, useState} from 'react'
import {Icon} from '../Icons'
import {playbackError, readAssetPlayback, type MediaBinding, type Playback} from './mediaPreview'

type ReadyPlayback = Omit<Playback,'bytes'> & {src:string}
const lifetime = 5 * 60 * 1000

function clock(seconds:number) {
  const minutes=Math.floor(seconds/60)
  return String(minutes)+':'+String(Math.floor(seconds)%60).padStart(2,'0')
}

export function AssetPlayback({binding}: {binding:MediaBinding}) {
  const [ready,setReady]=useState<ReadyPlayback>()
  const [loading,setLoading]=useState(false)
  const [loaded,setLoaded]=useState(false)
  const [playing,setPlaying]=useState(false)
  const [position,setPosition]=useState(0)
  const [error,setError]=useState('')
  const live=useRef(false)
  const pending=useRef(false)
  const player=useRef<HTMLMediaElement|null>(null)
  const url=useRef<string|undefined>(undefined)
  const expiry=useRef<number|undefined>(undefined)
  const video=binding.mimeType==='video/webm'

  function release() {
    const element=player.current
    const stale=url.current
    url.current=undefined
    if (expiry.current!==undefined) window.clearTimeout(expiry.current)
    expiry.current=undefined
    if (element) {
      element.pause()
      element.removeAttribute('src')
      element.load()
    }
    if (stale) URL.revokeObjectURL(stale)
  }

  useLayoutEffect(()=>{
    live.current=true
    const pauseWhenHidden=()=>{ if (document.hidden) player.current?.pause() }
    document.addEventListener('visibilitychange',pauseWhenHidden)
    return ()=>{
      live.current=false
      document.removeEventListener('visibilitychange',pauseWhenHidden)
      release()
    }
  },[])

  function close(message='') {
    release()
    setReady(undefined)
    setLoaded(false)
    setPlaying(false)
    setPosition(0)
    setError(message)
  }

  async function open() {
    if (pending.current) return
    pending.current=true
    setLoading(true)
    setError('')
    try {
      const {bytes,duration,width,height}=await readAssetPlayback(binding)
      if (!live.current) return
      url.current=URL.createObjectURL(bytes)
      setReady({src:url.current,duration,width,height})
      expiry.current=window.setTimeout(()=>close('预览会话已结束。打开预览可再次校验此版本。'),lifetime)
    } catch (cause) {
      if (live.current) setError(playbackError(cause))
    } finally {
      pending.current=false
      if (live.current) setLoading(false)
    }
  }

  function loadedMetadata() {
    const element=player.current
    if (!element || !ready) return
    if (!Number.isFinite(element.duration) || Math.abs(element.duration-ready.duration)>0.35 ||
      (element instanceof HTMLVideoElement && (element.videoWidth!==ready.width || element.videoHeight!==ready.height))) {
      close('播放设备报告的时长或尺寸与预览文件不符。')
      return
    }
    setLoaded(true)
  }

  async function toggle() {
    const element=player.current
    if (!element || !loaded) return
    if (!element.paused) {
      element.pause()
      return
    }
    try { await element.play() }
    catch { if (live.current && url.current) setError('播放未能开始，请重试。') }
  }

  function seek(value:number) {
    const element=player.current
    if (!element || !loaded || !Number.isFinite(value)) return
    element.currentTime=Math.max(0,Math.min(element.duration,value))
    setPosition(element.currentTime)
  }

  const props=ready && {
    src:ready.src,
    preload:'metadata',
    onLoadedMetadata:loadedMetadata,
    onPlay:()=>setPlaying(true),
    onPause:()=>setPlaying(false),
    onEnded:()=>setPlaying(false),
    onTimeUpdate:()=>{ if (player.current) setPosition(player.current.currentTime) },
    onError:()=>{ if (live.current && url.current) close('当前播放器无法解码这个版本。') },
  }
  return <div className="asset-playback" aria-label={video?'视频预览':'音频预览'}>
    {ready && props ? <>
      {video
        ? <video {...props} playsInline onResize={()=>{if(loaded)loadedMetadata()}} ref={element=>{ if (element) player.current=element }}/>
        : <audio {...props} ref={element=>{ if (element) player.current=element }}/>}
      <div className="asset-playback-controls">
        <button type="button" className="ev-text-action" disabled={!loaded} onClick={()=>void toggle()}>
          {playing?'暂停':'播放'}
        </button>
        <input type="range" disabled={!loaded} min={0} max={ready.duration} step={0.01}
          value={Math.min(position,ready.duration)} aria-label="播放位置" onChange={event=>seek(Number(event.target.value))}/>
        <span>{clock(position)} / {clock(ready.duration)}</span>
        <button type="button" className="ev-text-action" onClick={()=>close()}>关闭预览</button>
      </div>
    </> : <button type="button" className="ev-text-action" disabled={loading} onClick={()=>void open()}>
      <Icon name={video?'film':'clockLine'} size={18}/>{loading?'正在校验文件…':video?'打开视频预览':'打开音频预览'}
    </button>}
    {error && <p role="alert">{error}</p>}
  </div>
}
