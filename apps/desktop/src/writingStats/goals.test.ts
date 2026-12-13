import { expect, it } from 'vitest'
import { buildGoals, deadline, goalKey, progress, readGoals, writeGoals } from './goals'

it('calculates remaining characters per calendar day including deadline day, without reporting early completion', () => {
  const goals = buildGoals({daily:'00100',total:'1000',due:'2028-03-01'})
  expect(goals).toEqual({daily:100,total:1000,due:'2028-03-01'})
  expect(deadline(goals,599,'2028-02-28')).toEqual({days:3,pace:134})
  expect(deadline(goals,800,'2028-03-01')).toEqual({days:1,pace:200})
  expect(deadline(goals,800,'2028-03-02')).toEqual({days:0,pace:null})
  expect(progress(4999,5000)).toBe(99)
  expect(progress(5001,5000)).toBe(100)
  expect(progress(-3,200)).toBe(0)
  expect(progress(null,200)).toBeNull()
  expect(progress(226,null)).toBeNull()
})

it('persists only the settings for this project and work and keeps failed writes visible', () => {
  const a=goalKey('p','a'), b=goalKey('p','b'), c=goalKey('q','a')
  const records = new Map<string,string>()
  const storage = {getItem:(k:string)=>records.get(k) ?? null,setItem:(k:string,t:string)=>{records.set(k,t)}}
  const goals={daily:250,total:60000,due:null,body:'不能写入',chapter:'不能写入'}
  writeGoals(a,goals,storage)
  expect(JSON.parse(records.get(a)!)).toEqual({daily:250,total:60000,due:null})
  expect(readGoals(a,storage).daily).toBe(250)
  expect(readGoals(b,storage).daily).toBeNull()
  expect(readGoals(c,storage).daily).toBeNull()
  expect(goalKey('p.a','w')).not.toBe(goalKey('p','a.w'))
  expect(()=>writeGoals(a,goals,{setItem(){ throw Error('full') }})).toThrow()
  records.set(b,'{"daily":-2,"due":"2026-02-31"}')
  expect(readGoals(b,storage)).toEqual({daily:null,total:null,due:null})
})


it('rejects impossible dates and invalid goals and can clear a goal explicitly', () => {
  for (const daily of ['0','-1','1.2','2e3','1234567890']) {
    expect(()=>buildGoals({daily,total:'',due:''})).toThrow()
  }
  expect(()=>buildGoals({daily:'100',total:'',due:'2028-02-29'})).toThrow()
  expect(()=>buildGoals({daily:'100',total:'50000',due:'2027-02-29'})).toThrow()
  expect(buildGoals({daily:'',total:'',due:''})).toEqual({daily:null,total:null,due:null})
})
