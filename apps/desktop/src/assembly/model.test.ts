import {describe,it,expect} from 'vitest'
import {exportView,move,payload,plan,reapply,type Source,type Layout,type Placement} from './model'

const variant={id:'v',nodeId:'n',workId:'w',projectId:'p',name:'合成版本',revision:4,nodeRevision:1,isPrimary:true,
  text:'合成文本不得作为写入参数',reference:false,blockId:'b',blockRevision:3,ownerVariantId:'v'}
const sources=new Map<string,Source>([['v',{nodeTitle:'场景',itemId:'i',variant}]])
const occurrence=(n:number):Placement=>({linkId:'l'+n,nodeId:'n',variantId:'v',sourceItemId:'i',titleItemId:n?'t'+n:null,bodyItemId:'b'+n})
const doc:Layout={projectId:'p',workId:'w',documentId:'d',title:'选编',revision:3,placements:[occurrence(1),occurrence(0)]}

describe('custom arrangement of saved sources',()=>{
  it('submits choices and stable link IDs without accepting text or presentation IDs',()=>{
    const draft=plan(doc)
    const rows=move(draft.rows,1,0)
    expect(rows.map(r=>r.key)).toEqual(['l0','l1'])
    expect(draft.rows[0].key).toBe('l1')
    const request=payload('p','w',doc,{...draft,rows},'sha','key')
    expect(request.choices).toEqual([{linkId:'l0',variantId:'v',includeTitle:false},{linkId:'l1',variantId:'v',includeTitle:true}])
    expect(JSON.stringify(request)).not.toContain(variant.text)
    expect(request.expectedRevision).toBe(3)
    expect(move(rows,-1,0)).toBe(rows)
  })
  it('keeps live occurrence identity and treats a removed occurrence as new on historical reapply',()=>{
    const earlier={...doc,revision:1,placements:[occurrence(0),occurrence(2)]}
    const draft=reapply(doc,earlier,sources)
    expect(draft.rows.map(r=>r.linkId)).toEqual(['l0',null])
    expect(draft.rows.map(r=>r.includeTitle)).toEqual([false,true])
    expect(()=>reapply(doc,{...earlier,documentId:'other'},sources)).toThrow()
    expect(()=>reapply(doc,earlier,new Map())).toThrow()
  })
  it('uses presentation identities for export selection even when source and node are identical',()=>{
    const work=exportView(doc,sources)
    expect(work.chapters.map(c=>c.id)).toEqual(['b1','b0'])
    expect(work.chapters[1].title).toContain('不显示标题')
    expect(work.chapters.map(c=>c.text)).toEqual([variant.text,variant.text])
  })
})
