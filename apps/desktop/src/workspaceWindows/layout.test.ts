import { describe,expect,it } from 'vitest'
import { readWindowLayout,writeWindowLayout } from './layout'

const target = {workId:'11111111-2222-4333-8444-000000005001',chapterId:'11111111-2222-4333-8444-000000005002',
  documentId:'11111111-2222-4333-8444-000000005005'}
const home='11111111-2222-4333-8444-000000005003'
const another='11111111-2222-4333-8444-000000005004'
function fixture(){
  const raw=new Map<string,string>()
  const storage={getItem:(key:string)=>raw.get(key)??null,setItem:(key:string,value:string)=>{raw.set(key,value)}}
  return {storage,raw}
}

describe('project auxiliary window layout',()=>{
  it('remembers stable slots in order and keeps projects isolated',()=>{
    const {storage,raw}=fixture()
    const slots=[{role:'navigator' as const,target},{role:'reference' as const,target}]
    writeWindowLayout(home,slots,storage)
    expect(readWindowLayout(home,storage)).toEqual(slots)
    expect(readWindowLayout(another,storage)).toEqual([])
    const record=JSON.parse([...raw.values()][0])
    expect(record.version).toBe(2)
    expect(record.slots.map((slot:object)=>Object.keys(slot))).toEqual([['role','target'],['role','target']])
  })

  it('refuses to include manuscript text or overwrite damaged preferences',()=>{
    const {storage,raw}=fixture()
    expect(()=>writeWindowLayout(home,[{role:'navigator',target:{...target,text:'a draft'}} as never],storage)).toThrow()
    expect(raw.size).toBe(0)
    writeWindowLayout(home,[{role:'reference',target}],storage)
    const key=[...raw.keys()][0]
    raw.set(key,'{"version":99}')
    expect(()=>writeWindowLayout(home,[],storage)).toThrow()
    expect(raw.get(key)).toBe('{"version":99}')
  })

  it('keeps bounded screen hints with each independent target',()=>{
    const {storage}=fixture()
    const placement={preferOther:true,x:2500,y:4800,width:700,height:600}
    const slots=[{role:'navigator' as const,target,placement}]
    writeWindowLayout(home,slots,storage)
    expect(readWindowLayout(home,storage)).toEqual(slots)
    expect(()=>writeWindowLayout(home,[{...slots[0],placement:{...placement,x:10001}}],storage)).toThrow()
    expect(readWindowLayout(home,storage)).toEqual(slots)
  })

  it('recovers a v1 target only by an unambiguous saved chapter in its actual document',()=>{
    const {storage,raw}=fixture()
    writeWindowLayout(home,[{role:'navigator',target}],storage)
    const key=[...raw.keys()][0]
    const older=JSON.stringify({version:1,slots:[{role:'navigator',target:{workId:target.workId,chapterId:target.chapterId}}]})
    raw.set(key,older)
    expect(()=>readWindowLayout(home,storage)).toThrow()
    expect(()=>readWindowLayout(home,storage,[target,{...target,documentId:another}])).toThrow()
    expect(readWindowLayout(home,storage,[target])).toEqual([{role:'navigator',target}])
    expect(raw.get(key)).toBe(older)
    writeWindowLayout(home,[{role:'navigator',target}],storage,[target])
    expect(JSON.parse(raw.get(key)!).slots[0].target.documentId).toBe(target.documentId)
  })
})
