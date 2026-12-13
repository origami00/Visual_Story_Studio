import assert from 'node:assert/strict'
import {createServer} from 'vite'
import {chromium} from 'playwright'
import {chromiumExecutable,startService} from './studio-native.mjs'

const service=startService('shots::tests::chromium_transport')
let server,browser
try{
  const {ready,...ids}=await service.started
  assert.equal(ready,true)
  server=await createServer({configFile:false,logLevel:'error',server:{host:'127.0.0.1',port:0,hmr:false,watch:null},
    plugins:[{name:'synthetic-shots',configureServer(v){
      v.middlewares.use('/shot-test',(_,res)=>{res.setHeader('Content-Type','text/html; charset=utf-8');res.end('<!doctype html><html lang="zh-CN"><meta charset="utf-8"><div id="root"></div><script type="module" src="/tests/shots-fixture.tsx"></script></html>')})
    }}]})
  await server.listen()
  const url='http://127.0.0.1:'+server.httpServer.address().port+'/'
  browser=await chromium.launch({headless:true,executablePath:chromiumExecutable()})
  const page=await browser.newPage({viewport:{width:1160,height:780}})
  const errors=[],requests=[],exports=[]
  let unknown=true
  page.on('pageerror',e=>errors.push(e.message))
  page.setDefaultTimeout(10000)
  await page.route('**/*',r=>r.request().url().startsWith(url)?r.continue():r.abort())
  await page.exposeFunction('shotCommand',async(cmd,args)=>{
    const result=await service.request(cmd,args)
    if(cmd==='mutate_shot_list'){
      requests.push(args.request)
      if(!result.error && unknown){unknown=false;return {error:'MIGRATION_COMMIT_UNKNOWN'}}
    }
    if(cmd==='export_draft'){exports.push(args);assert.equal(result.value,'synthetic-delivery.txt')}
    return result
  })
  await page.addInitScript(ids=>{
    window.shotFixture=ids
    window.__TAURI_INTERNALS__={invoke:async(cmd,args)=>{
      const r=await window.shotCommand(cmd,args);if(r.error)throw r.error;return r.value
    }}
  },ids)
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const clean=()=>page.locator('main[data-dirty=false]').waitFor()
  const dirty=()=>page.locator('main[data-dirty=true]').waitFor()
  await page.goto(url+'shot-test')
  await button('从分镜建镜').click();await dirty()
  assert.equal(await field('来源分镜').inputValue(),ids.initialCardId)
  assert.equal(await field('镜头名称').inputValue(),'分镜 1')
  await field('镜头名称').fill('岭上回望')
  await field('制作状态').selectOption('planned')
  await button('保存镜头').click()
  await page.getByText('进入制作前需填写画面内容和预计时长。',{exact:true}).waitFor()
  assert.equal(requests.length,0)
  await field('预计时长（秒）').fill('2.375')
  await field('画面内容').fill('鞋底带起雪粒。')
  await field('台词').fill('甲：听。\n乙：是回声。')
  await field('声音与音乐').fill('山风')
  await field('景别').fill('特写')
  await field('机位与角度').fill('贴近地面')
  await field('运镜').fill('跟拍')
  await field('镜头与焦段').fill('50 mm')
  await field('素材用途').selectOption('分镜原画');await button('绑定此版本').click()
  await button('关闭镜头管理').click();await button('继续编辑').click()
  await button('保存镜头').click();await button('重试原提交').click();await clean()
  assert.deepEqual(requests[0],requests[1])
  const original=requests[0].action.shot
  assert.equal(original.sourceItemId,ids.initialCardId);assert.equal(original.durationMs,2375)
  assert.equal(original.pins.length,2);assert.equal(original.pins[0].versionId,original.pins[1].versionId)
  await button('新建镜头').click();await field('镜头名称').fill('谷底答复')
  await field('镜头来源').selectOption('node');await field('来源节点').selectOption({label:'抵达山顶'})
  await field('画面内容').fill('云层涌动');await field('预计时长（秒）').fill('1.125')
  await button('保存镜头').click();await clean();await button('前移镜头').click();await clean()
  assert.equal(await page.locator('.sh-list ol li strong').first().textContent(),'谷底答复')
  await button('关闭镜头管理').click();await button('打开制作镜头').click()
  await button('选择镜头 · 岭上回望').click();assert.equal(await field('台词').inputValue(),'甲：听。\n乙：是回声。')
  assert.equal(await field('预计时长（秒）').inputValue(),'2.375');assert.equal(await field('运镜').inputValue(),'跟拍')
  await page.locator('.sh-pin').first().scrollIntoViewIfNeeded()
  await page.locator('.sh-pin img').first().evaluate(async img=>{await img.decode();if(img.naturalWidth!==48 || img.naturalHeight!==32)throw Error('Synthetic raster decode failed')})
  await field('制作状态').selectOption('approved');await button('保存镜头').click();await clean()
  await button('导出交付单').click();await page.getByText(/已导出镜头交付单/).waitFor()
  assert.equal(exports.length,1);assert.match(exports[0].text,/001  谷底答复/)
  assert.match(exports[0].text,/002  岭上回望  \[已验收\]/);assert.match(exports[0].text,/00:00:01.125 → 00:00:03.500/)
  assert.ok(exports[0].text.includes(original.sourceItemId));assert.ok(exports[0].text.includes(original.pins[0].versionId))
  assert.ok(exports[0].text.includes('甲：听。\n乙：是回声。'))
  if(process.env.VSS_EVIDENCE_IMAGE)await page.screenshot({path:process.env.VSS_EVIDENCE_IMAGE})
  await field('镜头名称').dispatchEvent('compositionstart',{data:'测'})
  await dirty()
  await field('镜头名称').dispatchEvent('compositionend',{data:''})
  await clean()
  await page.setViewportSize({width:390,height:720})
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=390))
  await field('制作备注').fill('本窗口的镜头笔记');await dirty()
  const latest=(await service.request('read_shot_list',{projectId:ids.projectId,workId:ids.workId})).value
  const foreign={...requests[0],commandId:crypto.randomUUID(),expectedRevision:latest.revision,action:{kind:'putShot',shot:{...original,title:'另一窗口的修改'}}}
  assert.ok((await service.request('mutate_shot_list',{request:foreign})).value)
  await button('保存镜头').click();await button('保留为新镜头').click();await field('镜头名称').fill('独立镜头副本')
  await button('保存镜头').click();await clean()
  assert.notEqual(requests.at(-1).action.shot.id,original.id)
  await button('移除镜头').click();await button('确认移除').click();await clean()
  assert.equal(await page.locator('.sh-list ol li').count(),2)
  await field('台词').fill('未保存');await button('关闭镜头管理').click();await button('放弃并关闭').click()
  await button('打开制作镜头').click();await field('台词').waitFor()
  assert.notEqual(await field('台词').inputValue(),'未保存')
  assert.deepEqual(errors,[])
  console.log('Passed production shots from storyboard and node through SQLite, exact durations, media pins, delivery text, retry, conflict and reopen')
}finally{await browser?.close();await server?.close();await service.close()}
