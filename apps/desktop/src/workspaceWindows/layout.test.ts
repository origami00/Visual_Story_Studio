import { describe,expect,it } from 'vitest'
import { readWindowLayout,windowSnapshot,saveWindowLayout } from './layout'
import type { Spec,Target } from './api'

const writeWindowLayout=(project:string,slots:Spec[],storage:ReturnType<typeof fixture>['storage'],known:Target[]=[]) =>
  saveWindowLayout(windowSnapshot(project,storage,known),slots,storage)

const target = {workId:'11111111-2222-4333-8444-000000005001',chapterId:'11111111-2222-4333-8444-000000005002',
  documentId:'11111111-2222-4333-8444-000000005005'}
const home='11111111-2222-4333-8444-000000005003'
const another='11111111-2222-4333-8444-000000005004'
function fixture(){
  const raw=new Map<string,string>()
  const storage={getItem:(key:string)=>raw.get(key)??null,setItem:(key:string,value:string)=>{raw.set(key,value)}}
  return {storage,raw}
}

describe('project auxiliary window layout',async()=>{
  it('remembers stable slots in order and keeps projects isolated',async()=>{
    const {storage,raw}=fixture()
    const slots=[{role:'navigator' as const,target},{role:'reference' as const,target}]
    await writeWindowLayout(home,slots,storage)
    expect(readWindowLayout(home,storage)).toEqual(slots)
    expect(readWindowLayout(another,storage)).toEqual([])
    const record=JSON.parse([...raw.values()][0])
    expect(record.version).toBe(3)
    expect(record.revision).toBe(1)
    expect(record.slots.map((slot:object)=>Object.keys(slot))).toEqual([['role','target'],['role','target']])
  })

  it('refuses to include manuscript text or overwrite damaged preferences',async()=>{
    const {storage,raw}=fixture()
    await expect(async()=>writeWindowLayout(home,[{role:'navigator',target:{...target,text:'a draft'}} as never],storage)).rejects.toThrow()
    expect(raw.size).toBe(0)
    await writeWindowLayout(home,[{role:'reference',target}],storage)
    const key=[...raw.keys()][0]
    raw.set(key,'{"version":99}')
    await expect(async()=>writeWindowLayout(home,[],storage)).rejects.toThrow()
    expect(raw.get(key)).toBe('{"version":99}')
  })

  it('keeps bounded screen hints with each independent target',async()=>{
    const {storage}=fixture()
    const placement={preferOther:true,x:2500,y:4800,width:700,height:600}
    const slots=[{role:'navigator' as const,target,placement}]
    await writeWindowLayout(home,slots,storage)
    expect(readWindowLayout(home,storage)).toEqual(slots)
    await expect(async()=>writeWindowLayout(home,[{...slots[0],placement:{...placement,x:10001}}],storage)).rejects.toThrow()
    expect(readWindowLayout(home,storage)).toEqual(slots)
  })

  it('recovers a v1 target only by an unambiguous saved chapter in its actual document',async()=>{
    const {storage,raw}=fixture()
    await writeWindowLayout(home,[{role:'navigator',target}],storage)
    const key=[...raw.keys()][0]
    const older=JSON.stringify({version:1,slots:[{role:'navigator',target:{workId:target.workId,chapterId:target.chapterId}}]})
    raw.set(key,older)
    expect(()=>readWindowLayout(home,storage)).toThrow()
    expect(()=>readWindowLayout(home,storage,[target,{...target,documentId:another}])).toThrow()
    expect(readWindowLayout(home,storage,[target])).toEqual([{role:'navigator',target}])
    expect(raw.get(key)).toBe(older)
    await writeWindowLayout(home,[{role:'navigator',target}],storage,[target])
    expect(JSON.parse(raw.get(key)!).slots[0].target.documentId).toBe(target.documentId)
  })

  it('rejects a stale owner and a pending save retired by the writer',async()=>{
    const {storage}=fixture()
    const one=windowSnapshot(home,storage)
    const two=windowSnapshot(home,storage)
    const first=await saveWindowLayout(one,[{role:'reference',target}],storage)
    await expect(saveWindowLayout(two,[{role:'navigator',target}],storage)).rejects.toThrow('另一窗口')
    await expect(saveWindowLayout(first,[],storage,()=>false)).rejects.toThrow('另一窗口')
    expect(windowSnapshot(home,storage)).toEqual(first)
    const next=await saveWindowLayout(first,[{role:'navigator',target}],storage)
    const back=await saveWindowLayout(next,first.slots,storage)
    expect(back.revision).toBe(3)
    await expect(saveWindowLayout(first,[],storage)).rejects.toThrow('另一窗口')
    expect(windowSnapshot(home,storage)).toEqual(back)
  })

  it('checks every saved value and declines malformed or exhausted generations',async()=>{
    const {storage,raw}=fixture()
    const key='vss.writer.workspaces.v1.'+home
    for (const value of ['{"version":3,"revision":4,"slots":[],"sl\\u006fts":[]}',
      '{"version":2,"slots":[],"version":1}','{"version":3,"revision":0,"slots":[]}',
      '{"version":3,"revision":1.5,"slots":[]}','{"version":3,"slots":[],"extra":0}']) {
      raw.set(key,value)
      expect(()=>windowSnapshot(home,storage)).toThrow()
      expect(raw.get(key)).toBe(value)
    }
    const full=JSON.stringify({version:3,revision:Number.MAX_SAFE_INTEGER,slots:[]})
    raw.set(key,full)
    await expect(saveWindowLayout(windowSnapshot(home,storage),[],storage)).rejects.toThrow()
    expect(raw.get(key)).toBe(full)
    raw.clear()
    const base=windowSnapshot(home,storage)
    await expect(saveWindowLayout(base,[],{...storage,setItem(){throw Error('quota')}})).rejects.toThrow('存储空间')
    await expect(saveWindowLayout(base,[],{...storage,setItem(){}})).rejects.toThrow('另一窗口')
    expect(windowSnapshot(home,storage)).toEqual(base)
  })
})
