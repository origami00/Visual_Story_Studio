import {describe,expect,it} from 'vitest'
import {hasSource,relationAt,stateAt,type Change,type Edge,type PersonalContext,type Position} from './context'

const time=(id:string,tick:number,ext:Partial<Position>={}):Position=>({
  id,eventId:id,timelineId:'line',timeline:'线',model:'linear',worldId:'w',world:'世界',calendarId:'cal',calendar:'历',
  precision:'exact',label:'',start:tick,end:null,hasEnd:false,...ext,
})
const t1=time('a',1),t2=time('b',2),t3=time('c',3)
const data:PersonalContext={projectId:'p',characterId:'one',times:[t1,t2,t3],timeRelations:[],cyclicOrderLines:[],cards:[],events:[],changes:[],relations:[],transfers:[],appearances:[],viewpoints:[],protagonists:[],loops:[],arcs:[]}
const edge:Edge={id:'edge',fromId:'one',from:'同名',toId:'two',to:'同名',startEvent:'a',endEvent:'c',type:'伙伴',description:'',status:'ended'}
const ch=(id:string,timeId:string|null,value:string):Change=>({id,stateId:'s',state:'值',category:'状态',eventId:timeId??'a',before:null,after:value,description:'',timeId,transferId:null})
describe('person-scoped recorded story time',()=>{
  it('uses inclusive/exclusive boundaries, never narrative order or DB creation time',()=>{
    expect(relationAt(data,edge,t1)).toBe('有效')
    expect(relationAt(data,edge,t2)).toBe('有效')
    expect(relationAt(data,edge,t3)).toBe('已结束')
    expect(relationAt(data,edge,time('past',0))).toBe('尚未开始')
    expect(relationAt(data,edge,time('else',10,{timelineId:'parallel'}))).toBe('未确定')
  })
  it('does not carry states over other calendars, opaque, overlapping or contradictory coordinates',()=>{
    for(const t of [time('b',2,{calendarId:'other'}), time('b',2,{precision:'relative'}),time('b',2,{model:'paradoxical'})]){
      expect(stateAt(data,[ch('x','a','A')],t).change).toBeUndefined()
    }
    const initial=ch('x','a','A')
    expect(stateAt({...data,times:[{...t1,hasEnd:true,end:null},t2]},[initial],t2).change).toBeUndefined()
    expect(stateAt({...data,times:[{...t1,hasEnd:true,end:3},t2]},[initial],t2).change).toBeUndefined()
    expect(stateAt({...data,timeRelations:[{id:'r',from:'a',to:'b',line:'line',kind:'after'}]},[initial],t2).change).toBeUndefined()
  })
  it('accepts a scoped authored partial order and refuses cyclic or global-only evidence',()=>{
    const times=[{...t1,precision:'relative',start:null},{...t2,precision:'relative',start:null}]
    const edges=[{id:'rel',from:'a',to:'b',line:'line',kind:'before'}]
    const d={...data,times,timeRelations:edges}
    const change=ch('change','a','有记录')
    expect(stateAt(d,[change],times[1]).change).toBe(change)
    expect(stateAt({...d,cyclicOrderLines:['line']},[change],times[1]).change).toBeUndefined()
    expect(stateAt({...d,timeRelations:[{...edges[0],line:null}]},[change],times[1]).change).toBeUndefined()
    const globalOpposite={...edges[0],line:null,kind:'after'}
    for(const timeRelations of [[globalOpposite,...edges],[...edges,globalOpposite]])
      expect(stateAt({...d,timeRelations},[change],times[1]).change).toBeUndefined()
  })
  it('requires one latest fact and excludes explicit out-of-line placements',()=>{
    const one=ch('x','a','A'),two=ch('y','b','B')
    expect(stateAt(data,[two,one],t3).change).toBe(two)
    expect(stateAt(data,[one,ch('other','a','different')],t3).change).toBeUndefined()
    expect(stateAt(data,[one,ch('loose',null,'unplaced')],t3).change).toBeUndefined()
    const outside=time('out',0,{timelineId:'other'})
    expect(stateAt({...data,times:[...data.times,outside]},[one,ch('outside','out','outside')],t3).change).toBe(one)
  })
  it('keeps multiple occurrences and unresolved loops uncertain even when timestamps overlap',()=>{
    expect(relationAt({...data,times:[...data.times,time('also',1,{eventId:'a'})]},edge,t2)).toBe('未确定')
    expect(relationAt({...data,loops:[{id:'lo',name:'回环',kind:'paradox',status:'unknown',eventId:'b'}]},edge,t2)).toBe('未确定')
    expect(relationAt(data,{...edge,startEvent:'c',endEvent:'a'},t2)).toMatch(/冲突/)
  })
  it('revalidates source scope by exact person, node and work IDs',()=>{
    const scoped={...data,appearances:[{id:'u',nodeId:'n',node:'同名节点',workId:'w',work:'作品',cardId:'l',description:'',archived:false}]}
    expect(hasSource(scoped,{kind:'node',personId:'one',id:'n',workId:'w'})).toBe(true)
    expect(hasSource(scoped,{kind:'node',personId:'two',id:'n',workId:'w'})).toBe(false)
    expect(hasSource(scoped,{kind:'node',personId:'one',id:'n',workId:'another'})).toBe(false)
  })
})
