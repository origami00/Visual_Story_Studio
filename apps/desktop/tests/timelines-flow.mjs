// Synthetic command double. The production component still uses the public Tauri invoke bridge.
import assert from 'node:assert/strict'
import { chromium } from 'playwright'
import { createServer } from 'vite'

const graph = {revision:0, worlds:[{id:'w1',name:'合成港口'},{id:'w2',name:'合成镜界'}],
  events:[{id:'a',title:'信号出现'},{id:'b',title:'航船返港'}],
  calendars:[{id:'harbor',worldId:'w1',name:'港口历'},{id:'lunar',worldId:null,name:'双月历'}],
  timelines:[],eventTimes:[],timeRelations:[],transfers:[],loops:[]}
const records = {
  Timeline:['timelines','timeline'],EventTime:['eventTimes','eventTime'],TimeRelation:['timeRelations','relation'],
  Transfer:['transfers','transfer'],Loop:['loops','loop'],
}
const receipts=new Map()
let lose=false, retry=false, failReads=false
function invoke(cmd,payload) {
  if(cmd==='read_timeline_graph'){
    assert.deepEqual(payload,{projectId:'synthetic-project'})
    if(failReads)throw Error('READ_FAILED')
    return structuredClone(graph)
  }
  assert.equal(cmd,'mutate_timeline_graph')
  const request=payload.request
  assert.equal(request.projectId,'synthetic-project')
  assert.equal(request.documentId,'synthetic-document')
  if(receipts.has(request.commandId)){
    assert.deepEqual(request,receipts.get(request.commandId));retry=true;return structuredClone(graph)
  }
  if(graph.revision!==request.expectedRevision)throw Error('REVISION_CONFLICT')
  const action=request.action
  const putting=action.kind.startsWith('put')
  const [key,field]=records[action.kind.replace(/^(put|remove)/,'')]
  const item=action[field],id=putting?item.id:action.id
  if(action.kind==='removeTimeline' && graph.eventTimes.some(t=>t.timelineId===id))throw Error('TIMELINE_REFERENCED')
  const index=graph[key].findIndex(x=>x.id===id)
  if(putting){ if(index<0)graph[key].push(item);else graph[key][index]=item }
  else {assert.notEqual(index,-1);graph[key].splice(index,1)}
  graph.revision++
  receipts.set(request.commandId,structuredClone(request))
  if(lose){lose=false;throw Error('MIGRATION_COMMIT_UNKNOWN')}
  return structuredClone(graph)
}
const server=await createServer({configFile:false,logLevel:'error',server:{host:'127.0.0.1',port:0,watch:null},
  plugins:[{name:'timeline-entry',configureServer(s){
    s.middlewares.use('/timeline-test',(_req,res)=>{
      res.setHeader('Content-Type','text/html; charset=utf-8')
      res.end('<!doctype html><html lang="zh-CN"><meta charset="utf-8"><div id="root"></div><script type="module" src="/tests/timelines-fixture.tsx"></script></html>')
    })
  }}]})
let browser
try {
  await server.listen()
  browser=await chromium.launch({executablePath:process.env.CHROMIUM_PATH || '/usr/bin/chromium',headless:true})
  const page=await browser.newPage({viewport:{width:1140,height:790}})
  page.setDefaultTimeout(10000)
  const errors=[]
  page.on('pageerror',e=>errors.push(e.message))
  await page.exposeFunction('timelineInvoke',(cmd,payload)=>{
    try{return {value:invoke(cmd,payload)}}catch(e){return {error:e.message}}
  })
  await page.addInitScript(()=>{
    window.__TAURI_INTERNALS__={invoke:async(cmd,data)=>{
      const result=await window.timelineInvoke(cmd,data)
      if(result.error)throw result.error
      return result.value
    }}
  })
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const text=value=>page.getByText(value,{exact:true})
  const finish=async name=>{
    await button(name).click()
    await page.locator('dialog.tl-dialog').waitFor({state:'detached'})
    await page.locator('.studio[data-dirty=false]').waitFor()
  }
  const line=async(name,parentId=null)=>{
    await button('新时间线').click()
    await field('时间线名称').fill(name)
    if(parentId){await field('母时间线').selectOption(parentId);await field('分支触发事件').selectOption('a')}
    await finish('保存时间线')
    assert.equal(graph.timelines.at(-1).name,name)
    return graph.timelines.at(-1).id
  }
  const choose=async(world,id)=>{
    await field('选择世界').selectOption(world)
    await page.locator('.tl-tree button').filter({has:page.getByText(graph.timelines.find(t=>t.id===id).name,{exact:true})}).click()
  }
  const position=async(id,precision,label,calendar,start,end)=>{
    await button('定位事件').click()
    await field('发生事件').selectOption(id)
    await field('时间精度').selectOption(precision)
    await field('本地时间描述').fill(label)
    if(calendar)await field('历法').selectOption(calendar)
    if(start!==null)await field('开始坐标').fill(String(start))
    if(end!==null)await field('结束坐标').fill(String(end))
    await finish('保存事件时间')
    return graph.eventTimes.at(-1).id
  }
  await page.goto('http://127.0.0.1:'+server.httpServer.address().port+'/timeline-test')
  const main=await line('原初航线')
  const child=await line('逆流支线',main)
  await field('选择世界').selectOption('w2')
  const mirror=await line('镜中主线')
  await button('编辑时间线').click()
  assert.equal(await field('母时间线').locator('option').count(),1)
  await button('取消').click()
  const end=await position('a','exact','镜面初日','lunar',2,null)
  await choose('w1',main)
  const source=await position('a','exact','起航后第九日','harbor',9,12)
  await button('编辑事件时间 · 信号出现 · 起航后第九日').click()
  assert.equal(await field('发生事件').isDisabled(),true)
  assert.equal(await field('所在时间线').isDisabled(),true)
  await button('取消').click()
  await position('b','exact','另一历日','lunar',2,null)
  await position('b','relative','散雾之后',null,null,null)
  assert.equal(await page.locator('.tl-axis').count(),2)
  assert.equal(await page.locator('.tl-unplaced button').count(),1)
  await button('定位事件').click()
  await field('开始坐标').fill('8')
  await field('时间精度').selectOption('unknown')
  assert.equal(await field('开始坐标').count(),0)
  await field('本地时间描述').fill('日子未明')
  await finish('保存事件时间')
  assert.equal(graph.eventTimes.at(-1).start,null)
  await button('时间关系').click()
  await button('添加时间关系').click()
  assert.equal(await field('关系范围').inputValue(),main)
  await field('目标事件').selectOption('a')
  await button('保存时间关系').click()
  await text('同一事件仅可循环或穿越至自身。').waitFor()
  await field('时序关系').selectOption('loops_to')
  await finish('保存时间关系')
  await button('添加时间关系').click()
  await field('关系范围').selectOption('')
  await field('时序关系').selectOption('simultaneous')
  await finish('保存时间关系')
  assert.equal(graph.timeRelations.length,2)
  await button('转移路径').click()
  await button('添加转移路径').click()
  assert.equal(await field('来源时间线').inputValue(),main)
  assert.equal(await field('目标时间线').inputValue(),mirror)
  await field('来源时间点').selectOption(source)
  await field('目标时间点').selectOption(end)
  await field('转移类型').fill('镜面折返')
  await finish('保存转移路径')
  await button('定位时间线 · 合成镜界 / 镜中主线').click()
  assert.equal(await field('选择世界').inputValue(),'w2')
  await button('世界网络').click()
  assert.equal(await page.getByRole('button',{name:/^定位图中时间线 ·/}).count(),3)
  await button('编辑分支 · 原初航线 → 逆流支线').press('Enter')
  assert.equal(await field('母时间线').inputValue(),main)
  await button('取消').click()
  await button('编辑转移 · 原初航线 → 镜中主线 · 信号出现').press('Enter')
  assert.equal(await field('来源时间点').inputValue(),source)
  await button('取消').click()
  await button('放大网络').click()
  await button('适应全图').click()
  await button('定位图中时间线 · 合成港口 / 逆流支线').press('Enter')
  assert.equal(await field('选择世界').inputValue(),'w1')

  await button('叙事闭环').click()
  await button('添加闭环').click()
  await field('闭环名称').fill('合成的回返')
  await button('添加成员').click();await button('添加成员').click();await button('添加成员').click()
  await field('角色 3').fill('回到原点')
  await button('上移成员 3').click()
  await finish('保存闭环')
  assert.deepEqual(graph.loops[0].events.map(e=>e.eventId),['a','a','b'])
  assert.equal(graph.loops[0].events[1].role,'回到原点')
  const timesBefore=structuredClone(graph.eventTimes)
  await button('编辑闭环 · 合成的回返').click()
  await field('闭环说明').fill('草稿仍在')
  await field('闭环说明').press('Escape')
  await button('继续编辑').click()
  assert.equal(await field('闭环说明').inputValue(),'草稿仍在')
  graph.loops[0].description='远端说明';graph.revision++
  await button('保存闭环').click()
  await button('对照磁盘版本').click()
  await page.getByText('远端说明',{exact:false}).waitFor()
  await button('以此版本继续编辑').click()
  assert.equal(graph.loops[0].description,'远端说明')
  assert.equal(await field('闭环说明').inputValue(),'草稿仍在')
  lose=true
  await button('保存闭环').click()
  await button('核对并重试').waitFor()
  const committed=graph.revision
  assert.equal(await field('闭环说明').isDisabled(),true)
  await finish('核对并重试')
  assert.equal(graph.revision,committed);assert.equal(retry,true)
  assert.deepEqual(graph.eventTimes,timesBefore)
  await choose('w1',main)
  await button('编辑时间线').click()
  await button('移除时间线').click()
  await button('确认移除').click()
  await text('其他记录仍在使用这项内容。请先处理引用。').waitFor()
  await button('取消').click()
  await button('编辑闭环 · 合成的回返').click()
  await button('移除闭环').click()
  await finish('确认移除')
  assert.equal(graph.loops.length,0)
  assert.deepEqual(graph.eventTimes,timesBefore)
  failReads=true
  await button('刷新时间网络').click()
  await button('重试读取').waitFor()
  assert.equal(await button('编辑时间线').isDisabled(),true)
  failReads=false
  await button('重试读取').click()
  await button('重试读取').waitFor({state:'hidden'})
  await page.setViewportSize({width:390,height:660})
  await field('选择时间线').selectOption(child)
  await button('时间关系').click()
  await button('编辑时间关系 · 信号出现 同时 航船返港').click()
  await field('说明').fill('窄屏修改')
  await finish('保存时间关系')
  assert.equal(graph.timeRelations.find(r=>r.relationType==='simultaneous').description,'窄屏修改')
  assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true)
  await button('关闭叙事时空').click()
  await button('打开时空').click()
  await button('时间关系').click()
  await text('窄屏修改').waitFor()
  assert.deepEqual(await page.evaluate(()=>[localStorage.length,sessionStorage.length]),[0,0])
  assert.deepEqual(errors,[])
  console.log('PASS timelines: world-scoped branches, calendars, relative and unknown time, self loop, global relation, transfer anchors, interactive topology, ordered recurring members, guarded delete, conflict, same-ID retry and narrow reopen')
} finally {
  if(browser)await browser.close()
  await server.close()
}
