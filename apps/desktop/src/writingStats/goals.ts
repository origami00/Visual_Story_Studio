import { localDay } from './activity'

export interface Goals {
  daily: number | null
  total: number | null
  due: string | null
}
export interface GoalDraft { daily:string; total:string; due:string }

export function goalKey(projectId:string, workId:string) {
  return 'vss.writer.stats.goals.v1.' + JSON.stringify([projectId, workId])
}

function target(input: string) {
  const value = input.trim()
  if (!value) return null
  if (!/^\d{1,9}$/.test(value) || Number(value) < 1)
    throw new Error('目标请输入 1 至 999999999 的整数，留空可取消目标。')
  return Number(value)
}

export function buildGoals(fields: GoalDraft): Goals {
  const daily = target(fields.daily)
  const total = target(fields.total)
  const due = fields.due || null
  if (due) {
    if (typeof due !== 'string') throw new Error('截止日期无效。')
    localDay(due)
    if (!total) throw new Error('设置截止日期前，请填写全书目标。')
  }
  return { daily, total, due }
}

export function editGoals(goals: Goals): GoalDraft {
  return {daily:String(goals.daily ?? ''), total:String(goals.total ?? ''), due:goals.due ?? ''}
}

export function readGoals(key:string, store?:Pick<Storage,'getItem'>): Goals {
  const empty = {daily:null, total:null, due:null}
  try {
    const raw = (store ?? localStorage).getItem(key)
    if (!raw || raw.length > 256) return empty
    const data = JSON.parse(raw)
    if (![data.daily, data.total].every(x=>x===null || Number.isSafeInteger(x)) ||
        !(data.due === null || typeof data.due === 'string')) return empty
    return buildGoals(editGoals(data))
  } catch { return empty }
}

export function writeGoals(key:string, goals: Goals, store?:Pick<Storage,'setItem'>) {
  // Rebuild the allowlist, even when callers supply a larger structural type.
  const data = buildGoals(editGoals(goals))
  try { (store ?? localStorage).setItem(key,JSON.stringify(data)) }
  catch { throw new Error('本机偏好未能保存，输入仍保留。请重试。') }
}

export function progress(actual:number|null, goal:number|null) {
  if (actual === null || !goal) return null
  return Math.max(0,Math.min(100,Math.floor(actual * 100 / goal)))
}

function ordinal(day:string) {
  const [year,month,date] = day.split('-').map(Number)
  return Date.UTC(year,month-1,date)/86400000
}

export function deadline(goals: Goals, count:number, today:string) {
  if (!goals.due || !goals.total) return null
  const days = Math.max(0, ordinal(goals.due)-ordinal(today)+1)
  const remaining = Math.max(0,goals.total-count)
  return { days, pace:days ? Math.ceil(remaining/days) : null }
}
