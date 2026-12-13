import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

let pauseRead
await runStudio(async({page,open,commands})=>{
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const key=n=>'00110011-2222-4333-8444-'+String(n).padStart(12,'0')
  const ids=await page.evaluate(async({person,twin})=>{
    const invoke=(cmd,args)=>window.__TAURI_INTERNALS__.invoke(cmd,args)
    const [{id:projectId}]=await invoke('list_projects',{})
    const directory=await invoke('worldbook_directory',{projectId})
    const book = name => {
      const work=directory.targets.find(t=>t.type==='work'&&t.name===name)
      return {workId:work.id,documentId:directory.targets.find(t=>t.type==='document'&&t.workId===work.id).id}
    }
    const current=book('远山'),source=book('雾港')
    const sourceId=crypto.randomUUID(),targetId=crypto.randomUUID(),decoy=crypto.randomUUID()
    async function put(scope,id,characterId,coreBelief,finalState){
      const graph=await invoke('read_character_arcs',{projectId,workId:scope.workId})
      return invoke('mutate_character_arcs',{request:{projectId,...scope,expectedRevision:graph.revision,commandId:crypto.randomUUID(),action:{kind:'putArc',
        arc:{id,characterId,initialState:'值潮见习',coreBelief,centralConflict:'渡期变更',transformationDirection:'自行领航',finalState,arcType:'交班'}}}})
    }
    const one=await put(source,sourceId,person,'旧稿南港守则','守护旧灯塔')
    await put(source,sourceId,person,'新稿南港守则','修缮新灯塔')
    await put(source,decoy,twin,'另一个林渡的守则','独自离港')
    const own=await put(current,targetId,person,'北岸守则','守护北岸')
    return {projectId,current,source,sourceId,targetId,decoy,versionId:one.arcHistory.find(v=>v.arcId===sourceId).id,
      facts:own.changes,times:own.eventTimes,transfers:own.transfers}
  },{person:key(1),twin:key(2)})
  async function show(){
    if(await button('切换作品 · 雾港').count()){
      await button('切换作品 · 雾港').click()
      await page.locator('.work-row[title="远山"]').click()
    }
    await button('切换作品 · 远山').waitFor()
    await button('故事').click()
    await page.getByRole('menuitem',{name:'人物状态与弧光',exact:true}).click()
    await button('林渡 · '+key(1)).click()
    await button('作品弧光').click()
    await button('编辑弧光').click()
    await field('核心信念').waitFor()
  }
  await show()
  assert.equal(await field('核心信念').inputValue(),'北岸守则')
  await field('核心信念').fill('手填但未保存的守则')
  await field('核心冲突').fill('本作手写的潮位争议')
  await button('跨作品参照').click()
  const source=page.getByRole('region',{name:'跨作品弧光参照'})
  async function choose(checkPending=false){
    await field('参照作品').selectOption(ids.sourceId)
    assert.equal(await field('参照作品').locator('option').count(),2)
    await field('参照版本').selectOption(ids.versionId)
    await field('带入核心信念').check()
    await field('带入最终状态').check()
    await button('预览字段替换').click()
    const group=source.getByRole('group',{name:'确认替换草稿字段'})
    assert.match(await group.innerText(),/远山.*2 项/)
    assert.match(await group.innerText(),/手填但未保存的守则 → 旧稿南港守则/)
    assert.equal(await field('核心信念').inputValue(),'手填但未保存的守则')
    if(checkPending){
      let acknowledge,release
      const received=new Promise(resolve=>{acknowledge=resolve})
      const gate=new Promise(resolve=>{release=resolve})
      pauseRead=()=>{acknowledge();return gate}
      try{
        await group.getByRole('button',{name:'确认带入本作草稿'}).click()
        await Promise.race([received,new Promise((_,reject)=>{const t=setTimeout(()=>reject(Error('未收到来源复核')),15000);t.unref()})])
        await field('核心冲突').fill('来源核验期间手写的潮位争议')
      }finally{pauseRead=undefined;release()}
    }else await group.getByRole('button',{name:'确认带入本作草稿'}).click()
    await button('撤销本次带入').waitFor()
  }
  await choose(true)
  assert.equal(await field('最终状态').inputValue(),'守护旧灯塔')
  await field('最终状态').fill('带入后另写的结局')
  await button('撤销本次带入').click()
  assert.equal(await field('核心信念').inputValue(),'手填但未保存的守则')
  assert.equal(await field('最终状态').inputValue(),'带入后另写的结局')
  assert.equal(await field('核心冲突').inputValue(),'来源核验期间手写的潮位争议')
  await choose()
  await field('最终状态').fill('本作独定终局')
  await button('保存作品弧光').click()
  await page.locator('dialog.arc-dialog').waitFor({state:'detached'})
  await open()
  await show()
  assert.equal(await field('核心信念').inputValue(),'旧稿南港守则')
  assert.equal(await field('最终状态').inputValue(),'本作独定终局')
  assert.equal(await field('核心冲突').inputValue(),'来源核验期间手写的潮位争议')
  await button('取消').click()
  await button('弧光历史').click()
  const history=page.getByRole('region',{name:'本版字段来源'})
  await history.getByText('核心信念',{exact:true}).waitFor()
  assert.doesNotMatch(await history.innerText(),/最终状态/)
  await history.getByRole('button',{name:'查看参照版本'}).click()
  await history.getByText('旧稿南港守则',{exact:true}).waitFor()
  await history.getByRole('heading',{name:'本版字段来源 · 《雾港》 · v1'}).waitFor()
  const result=await page.evaluate(async({projectId,current,source})=>{
    const invoke=(workId)=>window.__TAURI_INTERNALS__.invoke('read_character_arcs',{projectId,workId})
    return {current:await invoke(current.workId),source:await invoke(source.workId)}
  },ids)
  const versions=result.current.arcHistory.filter(v=>v.arcId===ids.targetId)
  assert.equal(versions.length,2)
  assert.deepEqual(versions[0].reference,{workId:ids.source.workId,arcId:ids.sourceId,historyId:ids.versionId,version:1,headVersion:2,fields:['coreBelief']})
  assert.equal(result.source.arcs.find(a=>a.id===ids.sourceId).coreBelief,'新稿南港守则')
  assert.equal(result.source.arcs.find(a=>a.id===ids.decoy).coreBelief,'另一个林渡的守则')
  assert.deepEqual(result.current.changes,ids.facts)
  assert.deepEqual(result.current.eventTimes,ids.times)
  assert.deepEqual(result.current.transfers,ids.transfers)
  assert.equal(commands.filter(c=>c==='mutate_character_arcs').length,5)
  await button('作品弧光').click()
  await button('编辑弧光').click()
  await button('跨作品参照').click()
  await field('参照作品').selectOption(ids.sourceId)
  await field('带入核心信念').check()
  await button('预览字段替换').click()
  await button('确认带入本作草稿').click()
  await button('撤销本次带入').waitFor()
  await page.evaluate(async({projectId,source,sourceId})=>{
    const invoke=(name,args)=>window.__TAURI_INTERNALS__.invoke(name,args)
    const graph=await invoke('read_character_arcs',{projectId,workId:source.workId})
    const {version,...arc}=graph.arcs.find(a=>a.id===sourceId)
    await invoke('mutate_character_arcs',{request:{projectId,...source,commandId:crypto.randomUUID(),expectedRevision:graph.revision,
      action:{kind:'putArc',arc:{...arc,coreBelief:'来源校对后的第三版'}}}})
  },ids)
  await button('保存作品弧光').click()
  await button('对照磁盘版本').click()
  await button('以此版本继续编辑').click()
  await button('保存作品弧光').click()
  await page.getByText(/参照弧光、版本或字段已变化/).waitFor()
  assert.equal(await field('核心信念').inputValue(),'新稿南港守则')
  await button('撤销本次带入').click()
  assert.equal(await field('核心信念').inputValue(),'旧稿南港守则')
  await button('取消').click()
  const own=await page.evaluate(async({projectId,current})=>window.__TAURI_INTERNALS__.invoke('read_character_arcs',{projectId,workId:current.workId}),ids)
  assert.equal(own.arcs.find(a=>a.id===ids.targetId).version,2)
},{testName:'characters::context_tests::chromium_transport',timeoutMs:20000,
  afterReply:async cmd=>{if(cmd==='read_character_arcs'&&pauseRead){const hold=pauseRead;pauseRead=undefined;await hold()}},
  expectedError:(cmd,code)=>cmd==='mutate_character_arcs' && ['REVISION_CONFLICT','ARC_REFERENCE_CHANGED'].includes(code)})
