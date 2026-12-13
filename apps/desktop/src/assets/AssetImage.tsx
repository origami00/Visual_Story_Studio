import { useEffect, useRef, useState } from 'react'
import { Icon } from '../Icons'
import { readAssetImage } from './preview'
import './asset-image.css'

interface Props {
  projectId: string
  assetId: string
  versionId?: string | null
  alt: string
  thumbnail?: boolean
  refreshKey?: string | number
  className?: string
}

let active = 0
const queue: (() => void)[] = []
function schedule(read: () => Promise<void>) {
  const start = () => {
    active++
    void read().finally(() => {
      active--
      queue.shift()?.()
    })
  }
  if (active < 3) start()
  else queue.push(start)
  return () => {
    const index = queue.indexOf(start)
    if (index >= 0) queue.splice(index,1)
  }
}

export function AssetImage(props: Props) {
  return <Image key={JSON.stringify([props.projectId,props.assetId,props.versionId,props.refreshKey])} {...props}/>
}
function Image({projectId,assetId,versionId,alt,thumbnail=false,className=''}: Props) {
  const root = useRef<HTMLSpanElement>(null)
  const [visible,setVisible] = useState(!thumbnail)
  const [attempt,setAttempt] = useState(0)
  const [src,setSrc] = useState('')
  const [error,setError] = useState(false)
  useEffect(() => {
    if (!thumbnail) return
    const observer = new IntersectionObserver(entries => {
      setVisible(entries.some(entry => entry.isIntersecting))
    }, {rootMargin:'120px'})
    observer.observe(root.current!)
    return () => observer.disconnect()
  }, [thumbnail])
  useEffect(() => {
    if (!visible) { setSrc(''); return }
    let mounted = true
    setError(false)
    const cancel = schedule(async () => {
      try {
        const image = await readAssetImage(projectId,assetId,versionId)
        if (mounted) setSrc(image.src)
      } catch { if (mounted) setError(true) }
    })
    return () => { mounted = false; cancel() }
  }, [projectId,assetId,versionId,visible,attempt])
  return <span ref={root} className={'asset-image ' + className}>
    {src && !error ? <img alt={alt} src={src} draggable={false} onError={() => { setError(true);setSrc('') }}/> :
      <span className="asset-image-fallback"><Icon name="image" size={thumbnail?19:27}/>
        {!thumbnail && <>{error?'无法预览这张图片':'正在读取图片…'}{error &&
          <button type="button" onClick={() => setAttempt(n => n+1)}>重试预览</button>}</>}
      </span>}
  </span>
}
