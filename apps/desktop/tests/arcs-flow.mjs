// Browser interaction with the production adapter, using synthetic in-memory native replies.
import assert from 'node:assert/strict'
import { chromium } from 'playwright'
import { createServer } from 'vite'

const shared = {
  revision: 0,
  characters: [{id:'p1',name:'灯塔守望者'}, {id:'p2',name:'记录员'}],
  events: [{id:'e1',title:'灯塔发光'}, {id:'e2',title:'信号回响'}],
  worlds: [{id:'w1',name:'港口'}, {id:'w2',name:'镜界'}],
  timelines: [{id:'l1',worldId:'w1',name:'航线'}, {id:'l2',worldId:'w2',name:'倒影'}],
  eventTimes: [{id:'t1',eventId:'e1',timelineId:'l1',localTimeLabel:'第一日'}, {id:'t2',eventId:'e1',timelineId:'l2',localTimeLabel:'月升'},
    {id:'other',eventId:'e2',timelineId:'l2',localTimeLabel:'另一次月升'}],
  transfers: [{id:'x1',triggerEventId:'e1',sourceTimelineId:'l1',targetTimelineId:'l2',sourceEventTimeId:'t1',targetEventTimeId:'t2',transferType:'穿越'}],
  states: [], changes: [],
}
const workRecords = new Map(['work1','work2'].map(id => [id,{arcs:[],arcHistory:[]}]))
const receipts = new Map()
let lost = false, replay = false, failRead = false
const snapshot = workId => structuredClone({...shared,...workRecords.get(workId)})
function invoke(command,payload) {
  if (command === 'read_character_arcs') {
    assert.equal(payload.projectId,'synthetic')
    if(failRead)throw Error('READ_FAILED')
    return snapshot(payload.workId)
  }
  assert.equal(command,'mutate_character_arcs')
  const req=payload.request
  assert.equal(req.projectId,'synthetic')
  assert.equal(req.documentId,'doc'+req.workId.slice(-1))
  if(receipts.has(req.commandId)){
    assert.deepEqual(req,receipts.get(req.commandId));replay=true;return snapshot(req.workId)
  }
  if(req.expectedRevision!==shared.revision)throw Error('REVISION_CONFLICT')
  const action=req.action
  const work=workRecords.get(req.workId)
  const revision=shared.revision+1
  function version(arc,number,kind){
    work.arcHistory.push({id:'history-'+revision,arcId:arc.id,version:number,createdAt:revision,action:kind,arc:structuredClone(arc)})
  }
  switch(action.kind){
    case 'putState':{
      const index=shared.states.findIndex(s=>s.id===action.state.id)
      if(index<0)shared.states.push(action.state)
      else shared.states[index]=action.state
      break
    }
    case 'removeState':
      if(shared.changes.some(c=>c.stateId===action.id))throw Error('ARC_REFERENCED')
      shared.states=shared.states.filter(s=>s.id!==action.id)
      break
    case 'appendChange':
      assert.ok(!shared.changes.some(c=>c.id===action.change.id))
      shared.changes.push({...action.change,createdAt:revision})
      break
    case 'putArc':{
      assert.ok(!('version' in action.arc),'Do not submit response-only metadata')
      const index=work.arcs.findIndex(a=>a.id===action.arc.id)
      const number=index<0?1:work.arcs[index].version+1
      if(index<0)work.arcs.push({...action.arc,version:number})
      else work.arcs[index]={...action.arc,version:number}
      version(action.arc,number,index<0?'created':'edited')
      break
    }
    case 'removeArc':{
      const old=work.arcs.find(a=>a.id===action.id)
      const {version:number,...arc}=old
      version(arc,number+1,'removed')
      work.arcs=work.arcs.filter(a=>a.id!==action.id)
      break
    }
    default:throw Error('unexpected action '+action.kind)
  }
  shared.revision=revision;receipts.set(req.commandId,structuredClone(req))
  if(lost){lost=false;throw Error('MIGRATION_COMMIT_UNKNOWN')}
  return snapshot(req.workId)
}
const server=await createServer({configFile:false,logLevel:'error',server:{host:'127.0.0.1',port:0,watch:null},
  plugins:[{name:'arc-entry',configureServer(vite){
    vite.middlewares.use('/arc-test',(_request,response)=>{
      response.setHeader('Content-Type','text/html; charset=utf-8')
      response.end('<!doctype html><html lang="zh-CN"><meta charset="utf-8"><div id="root"></div><script type="module" src="/tests/arcs-fixture.tsx"></script></html>')
    })
  }}]})
let browser
try{
  await server.listen()
  browser=await chromium.launch({executablePath:process.env.CHROMIUM_PATH || '/usr/bin/chromium',headless:true})
  const page=await browser.newPage({viewport:{width:1110,height:780}})
  page.setDefaultTimeout(10000)
  const errors=[]
  page.on('pageerror',e=>errors.push(e.message))
  await page.exposeFunction('arcInvoke',(command,payload)=>{
    try{return {value:invoke(command,payload)}}catch(e){return {error:e.message}}
  })
  await page.addInitScript(()=>{
    window.__TAURI_INTERNALS__={invoke:async(command,payload)=>{
      const result=await window.arcInvoke(command,payload)
      if(result.error)throw result.error
      return result.value
    }}
  })
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const text=value=>page.getByText(value,{exact:true})
  async function finish(name){
    await button(name).click()
    await page.locator('dialog.arc-dialog').waitFor({state:'detached'})
    await page.locator('.studio[data-dirty=false]').waitFor()
  }
  await page.goto('http://127.0.0.1:'+server.httpServer.address().port+'/arc-test')
  await button('新建状态').click()
  await field('状态名称').fill('信任')
  await field('值类型').selectOption('integer')
  await finish('保存状态定义')
  await button('记录变化').click()
  assert.equal(await field('生效时间').locator('option').count(),3)
  await field('生效时间').selectOption('t1')
  assert.equal(await field('关联转移').isDisabled(),true)
  await field('生效时间').selectOption('t2')
  await field('关联转移').selectOption('x1')
  await field('变化前未知').uncheck()
  await field('变化前值').fill('4')
  await field('变化后值').fill('4.5')
  await button('追加事实').click()
  await page.getByRole('alert').waitFor()
  assert.equal(shared.changes.length,0)
  await field('变化后值').fill('7')
  await field('变化说明').fill('合成变化说明')
  await field('变化说明').press('Escape')
  await button('继续编辑').click()
  assert.equal(await field('变化后值').inputValue(),'7')
  lost=true
  await button('追加事实').click()
  await button('核对并重试').waitFor()
  await page.locator('.studio[data-dirty=true]').waitFor()
  const committed=shared.revision
  await finish('核对并重试')
  assert.equal(replay,true);assert.equal(shared.revision,committed)
  assert.equal(shared.changes.length,1)
  assert.deepEqual([shared.changes[0].beforeValue,shared.changes[0].afterValue,shared.changes[0].effectiveEventTimeId,shared.changes[0].transferId],[4,7,'t2','x1'])
  await button('编辑定义').click()
  assert.equal(await field('值类型').isDisabled(),true)
  await button('移除状态定义').click()
  await button('确认移除').click()
  await text('变化事实已引用这个状态。项目会保留原定义和值类型。').waitFor()
  await button('取消').click()
  await button('新建状态').click()
  await field('状态名称').fill('所知线索');await field('值类型').selectOption('object')
  await finish('保存状态定义')
  await button('记录变化').click()
  await field('变化后值').fill('["错误类型"]')
  await button('追加事实').click()
  await page.getByRole('alert').waitFor()
  assert.equal(shared.changes.length,1)
  await field('变化后值').fill('{"港口":["信号",3]}')
  await finish('追加事实')
  assert.equal(shared.changes[1].beforeValue,null)
  assert.deepEqual(shared.changes[1].afterValue,{'港口':['信号',3]})
  const frozenFacts=structuredClone(shared.changes)
  await button('作品弧光').click()
  await button('建立弧光').click()
  await field('弧光类型').fill('信念转变')
  await field('起始状态').fill('孤守')
  await field('核心信念').fill('灯火不能熄灭')
  await field('核心冲突').fill('是离港还是点灯')
  await field('转变方向').fill('从防备到协作')
  await field('最终状态').fill('试着求助')
  await finish('保存作品弧光')
  await button('编辑弧光').click()
  await field('最终状态').fill('共同守灯')
  workRecords.get('work1').arcs[0].centralConflict='其他窗口的修改';shared.revision++
  await button('保存作品弧光').click()
  await button('对照磁盘版本').click()
  await page.getByText('其他窗口的修改',{exact:false}).waitFor()
  await button('以此版本继续编辑').click()
  assert.equal(await field('最终状态').inputValue(),'共同守灯')
  assert.equal(workRecords.get('work1').arcs[0].finalState,'试着求助')
  await field('核心冲突').fill('其他窗口的修改')
  await finish('保存作品弧光')
  await button('弧光历史').click()
  assert.equal(await field('查看版本').locator('option').count(),2)
  await text('共同守灯').waitFor();await text('试着求助').waitFor()
  assert.deepEqual(shared.changes,frozenFacts)
  await button('关闭人物状态与弧光').click()
  await button('切换测试作品').click()
  await button('打开人物分析').click()
  await button('作品弧光').click()
  await button('建立弧光').waitFor()
  await button('弧光历史').click()
  await text('此人物在当前作品还没有弧光历史。').waitFor()
  await button('状态与变化').click()
  assert.equal(await field('选择状态').locator('option').count(),2)
  await page.setViewportSize({width:390,height:660})
  await field('选择人物').selectOption('p2')
  await button('新建状态').click()
  await field('状态名称').fill('草稿测试')
  await button('取消').click()
  await button('放弃更改').click()
  assert.equal(shared.states.length,2)
  await field('选择人物').selectOption('p1')
  failRead=true;await button('刷新人物记录').click()
  await button('重试读取').waitFor();assert.equal(await button('新建状态').isDisabled(),true)
  failRead=false;await button('重试读取').click()
  await button('重试读取').waitFor({state:'hidden'})
  await button('关闭人物状态与弧光').click()
  await button('切换测试作品').click()
  await button('打开人物分析').click()
  await button('作品弧光').click();await text('共同守灯').waitFor()
  await button('编辑弧光').click()
  await button('移除作品弧光').click()
  await finish('确认移除')
  await button('弧光历史').click()
  assert.equal(await field('查看版本').locator('option').count(),3)
  assert.deepEqual(shared.changes,frozenFacts)
  assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true)
  assert.deepEqual(await page.evaluate(()=>[localStorage.length,sessionStorage.length]),[0,0])
  assert.deepEqual(errors,[])
  console.log('PASS character states and arcs: typed facts, event-time/transfer scope, append retry, reference guard, per-work arc versions, conflict review, history comparison, deletion and narrow reopen')
}finally{
  if(browser)await browser.close()
  await server.close()
}
