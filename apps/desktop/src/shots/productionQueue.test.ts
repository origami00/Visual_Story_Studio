import { describe,expect,it } from 'vitest'
import { newShot, type ShotGraph } from './model'
import { emptyFilters,productionQueue,visibleQueue } from './productionQueue'

describe('production filters',()=>{
  it('keeps the saved sequence and separates fixed-media review from production status',()=>{
    const first={...newShot(),title:'先导镜头',durationMs:1250,productionStatus:'planned' as const}
    const manual={...newShot(),title:'站台人工验收',durationMs:3000,productionStatus:'approved' as const}
    const recorded={...newShot(),title:'站台素材复核',durationMs:null,productionStatus:'approved' as const}
    const pin={assetId:'coast',versionId:'coast-1',usageRole:'画面参考'}
    manual.pins=[pin]
    recorded.pins=[{...pin,versionId:'missing-fixed-version'}]
    const graph:ShotGraph={revision:3,workTitle:'海岸',shots:[first,manual,recorded],sources:[],nodes:[],
      assets:[{...pin,title:'原图',version:1,mimeType:'image/png',availability:'unverified'}],
      reviewEvidence:[{shotId:recorded.id,pin:recorded.pins[0],applies:false}]}
    const rows=productionQueue(graph)
    expect(rows[1].issues).toEqual(['unverified','manualApproval'])
    expect(rows[2].issues).toEqual(['duration','offline','staleApproval'])
    expect(visibleQueue(graph,rows,{...emptyFilters,status:'approved',query:'站台',issue:'manualApproval'}))
      .toMatchObject([{index:1,start:1250n}])
    expect(graph.shots.map(shot=>shot.id)).toEqual([first.id,manual.id,recorded.id])
  })
})
