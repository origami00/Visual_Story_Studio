import {imageFormats} from '../assets/preview'
import {schedule,type Shot,type Version} from './model'

export type ReviewRow = ReturnType<typeof schedule>[number]
export type ReviewCursor = {index:number;offset:bigint}
export type ReviewPin = {pin:Shot['pins'][number];version?:Version;kind:'image'|'video'|'unsupported'}

export function reviewPins(shot:Shot,versions:Version[]):ReviewPin[] {
  return shot.pins.map(pin=>{
    const version=versions.find(item=>item.assetId===pin.assetId&&item.versionId===pin.versionId)
    const mime=version?.mimeType??''
    return {pin,version,kind:imageFormats.includes(mime)?'image':mime==='video/webm'?'video':'unsupported'}
  })
}

export function playableEnd(rows:ReviewRow[]) {
  let end=0n
  for(const row of rows) {
    if(row.end===null)break
    end=row.end
  }
  return end
}

export function cursorAt(rows:ReviewRow[],absolute:bigint):ReviewCursor|undefined {
  const position=absolute<0n?0n:absolute
  let cursor:ReviewCursor|undefined
  for(let index=0;index<rows.length;index++) {
    const {start,end}=rows[index]
    if(start===null||end===null)break
    if(position<end)return {index,offset:position-start}
    cursor={index,offset:end-start}
  }
  return cursor
}

export function parseReviewTime(text:string):bigint|undefined {
  const match=/^(\d{1,18}):([0-5]\d):([0-5]\d)(?:\.(\d{1,3}))?$/.exec(text.trim())
  if(!match)return
  const [,hours,minutes,seconds,fraction='']=match
  return ((BigInt(hours)*60n+BigInt(minutes))*60n+BigInt(seconds))*1000n+BigInt(fraction.padEnd(3,'0'))
}
