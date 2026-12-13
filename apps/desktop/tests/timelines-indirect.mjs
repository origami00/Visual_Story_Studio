import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,commands})=>{
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const audit=page.getByRole('region',{name:'间接先后核查',exact:true})
  const ids=await page.evaluate(async()=>{
    const invoke=(name,args)=>window.__TAURI_INTERNALS__.invoke(name,args)
    const [{id:projectId}]=await invoke('list_projects',{})
    const directory=await invoke('worldbook_directory',{projectId})
    const documentId=directory.targets.find(t=>t.type==='document').id
    let graph=await invoke('read_event_graph',{projectId})
    const event=async title=>{
      const id=crypto.randomUUID()
      graph=await invoke('mutate_event_graph',{request:{projectId,documentId,commandId:crypto.randomUUID(),expectedRevision:graph.revision,
        action:{kind:'putEvent',event:{id,title,eventCategory:'潮汐记录',description:'',importance:3,narrativeFunctions:[]}}}})
      return id
    }
    const a=await event('箱扣入册'),b=await event('匣封落款'),c=await event('渡签交还')
    let times=await invoke('read_timeline_graph',{projectId})
    const line=times.timelines.find(t=>t.name==='港钟线').id,mirror=times.timelines.find(t=>t.name==='回声线').id
    const mutate=async action=>{times=await invoke('mutate_timeline_graph',{request:{projectId,documentId,
      commandId:crypto.randomUUID(),expectedRevision:times.revision,action}})}
    const pos=async(eventId,timelineId,start,end,localTimeLabel)=>{
      const id=crypto.randomUUID()
      await mutate({kind:'putEventTime',eventTime:{id,eventId,timelineId,calendarId:null,start,end,
        precision:start===null?'unknown':'exact',localTimeLabel}})
      return id
    }
    const at=await pos(a,line,11,14,'钟楼第十一刻'),bt=await pos(b,line,null,null,'记时模糊'),ct=await pos(c,line,13,null,'交还登记时刻')
    const mirrored=await pos(c,mirror,3,null,'镜岸另一日')
    const rel=async(sourceEventId,targetEventId,relationType,description)=>{
      const id=crypto.randomUUID()
      await mutate({kind:'putTimeRelation',relation:{id,sourceEventId,targetEventId,timelineId:line,relationType,description}})
      return id
    }
    const ab=await rel(a,b,'before','验箱后才签封。')
    const cb=await rel(c,b,'after','交还晚于签封。')
    const overlap=await rel(c,a,'overlaps','旧签另标重叠。')
    await rel(c,a,'travels_to','回程由另一规则登记。')
    return {projectId,documentId,line,mirror,a,b,c,at,bt,ct,mirrored,ab,cb,overlap}
  })
  const paper=audit.locator('[data-order-end="'+ids.c+'"]')
  async function show(){
    await button('故事').click()
    await page.getByRole('menuitem',{name:'多世界与时间线',exact:true}).click()
    await field('选择世界').selectOption({label:'北堤'})
    await button('时序核对').click()
    await button('矛盾核查').click()
    await field('跟踪事件').selectOption(ids.a)
    await paper.waitFor()
  }
  await show()
  await page.getByText('当前范围未发现直接标注冲突或严格先后成环。',{exact:true}).waitFor()
  assert.equal(await paper.getAttribute('data-order-status'),'conflict')
  assert.equal(await paper.locator('[data-order-relation]').count(),2)
  await paper.getByText('起始事件结束时，终点事件已经开始').waitFor()
  await paper.getByText('两端另有同时或重叠标注').waitFor()
  await paper.getByText('原标注 · 渡签交还 晚于 匣封落款').waitFor()
  await paper.locator('[data-order-relation="'+ids.cb+'"]').getByRole('button',{name:'打开标注'}).click()
  assert.equal(await field('时序关系').inputValue(),'after')
  await button('取消').click()
  await page.evaluate(async ({projectId,documentId,cb})=>{
    const invoke=(name,args)=>window.__TAURI_INTERNALS__.invoke(name,args)
    const graph=await invoke('read_timeline_graph',{projectId})
    const old=graph.timeRelations.find(r=>r.id===cb)
    await invoke('mutate_timeline_graph',{request:{projectId,documentId,commandId:crypto.randomUUID(),expectedRevision:graph.revision,
      action:{kind:'putTimeRelation',relation:{...old,description:'校对过的手记。'}}}})
  },ids)
  await paper.locator('[data-order-time="'+ids.ct+'"]').getByRole('button',{name:'核对时位'}).click()
  await page.getByText('先后链或来源记录已变化，请核对重新读取的证据。',{exact:false}).waitFor()
  assert.equal(await page.locator('dialog.tl-dialog').count(),0)
  await paper.getByText('校对过的手记。').waitFor()
  await paper.locator('[data-order-time="'+ids.ct+'"]').getByRole('button',{name:'核对时位'}).click()
  assert.equal(await field('开始坐标').inputValue(),'13')
  await field('开始坐标').fill('20')
  await button('保存事件时间').click()
  await page.locator('dialog.tl-dialog').waitFor({state:'detached'})
  await paper.getByText('起始事件结束时，终点事件已经开始').waitFor({state:'detached'})
  await paper.getByText('两端另有同时或重叠标注').waitFor()
  await paper.locator('[data-order-alternative="'+ids.overlap+'"]').getByRole('button',{name:'打开标注'}).click()
  await button('移除时间关系').click()
  await button('确认移除').click()
  await page.locator('dialog.tl-dialog').waitFor({state:'detached'})
  await paper.getByText('端点坐标与严格先后相容').waitFor()
  await open()
  await show()
  assert.equal(await paper.getAttribute('data-order-status'),'compatible')
  await field('选择世界').selectOption({label:'镜海'})
  await audit.getByText('本线没有从该事件出发的间接先后路径。').waitFor()
  const restored=await page.evaluate(async ({projectId})=>window.__TAURI_INTERNALS__.invoke('read_timeline_graph',{projectId}),ids)
  assert.equal(restored.eventTimes.find(t=>t.id===ids.ct).start,20)
  assert.equal(restored.eventTimes.find(t=>t.id===ids.mirrored).start,3)
  assert.equal(restored.eventTimes.find(t=>t.id===ids.bt).start,null)
  assert.equal(restored.timeRelations.some(r=>r.id===ids.overlap),false)
  assert.ok(restored.transfers.length && restored.loops.some(l=>l.loopType==='self_consistent'))
  assert.ok(commands.includes('read_temporal_proof'))
},{testName:'timelines::proof_tests::chromium_transport',timeoutMs:20000})
