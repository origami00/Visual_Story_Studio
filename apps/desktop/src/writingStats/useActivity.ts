import { useEffect, useMemo, useState } from 'react'
import { aggregate, localDate, localDay, type Activity, type ActivityQuery, type ActivityReader } from './activity'

export function useCalendar() {
  const [today,setToday] = useState(() => localDate())
  useEffect(() => {
    let timer: number
    function check() {
      window.clearTimeout(timer)
      const now = new Date()
      const date = localDate(now)
      setToday(date)
      timer = window.setTimeout(check, Math.max(100,localDay(date).dayEnd-now.getTime()+50))
    }
    check()
    window.addEventListener('focus',check)
    document.addEventListener('visibilitychange',check)
    return () => {
      window.clearTimeout(timer)
      window.removeEventListener('focus',check)
      document.removeEventListener('visibilitychange',check)
    }
  },[])
  return today
}

export function useActivity(query: ActivityQuery, reader: ActivityReader | undefined) {
  const [attempt,refresh] = useState(0)
  const ticket = useMemo(()=>({query,reader,attempt}),[query,reader,attempt])
  const [reply,update] = useState<{ticket:typeof ticket; data?:Activity; error?:string}>()
  useEffect(()=>{
    if (!reader) return
    let active = true
    async function run(read: ActivityReader) {
      try {
        const result = await read(query)
        if (active) update({ticket,data:aggregate(query,result)})
      } catch {
        if (active) update({ticket,error:'写作记录无法读取或与当前修订不一致，请刷新。'})
      }
    }
    void run(reader)
    return ()=>{ active=false }
  },[ticket])
  const live = reply?.ticket===ticket ? reply : undefined
  return { data:live?.data, error:live?.error, loading:!!reader && !live, reload:()=>refresh(n=>n+1) }
}
