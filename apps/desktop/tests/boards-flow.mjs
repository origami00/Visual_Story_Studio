import assert from 'node:assert/strict'
import { createServer } from 'vite'
import { chromium } from 'playwright'
import { chromiumExecutable, startService } from './studio-native.mjs'

const service=startService('boards::tests::chromium_transport')
let server,browser
try {
  const {projectId,workId,documentId}=await service.started
  server=await createServer({configFile:false,logLevel:'error',server:{host:'127.0.0.1',port:0,hmr:false,watch:null},
    plugins:[{name:'synthetic-storyboard',configureServer(vite){
      vite.middlewares.use('/board-test',(_,res)=>{
        res.setHeader('Content-Type','text/html; charset=utf-8')
        res.end('<!doctype html><html lang="zh-CN"><meta charset="utf-8"><div id="root"></div><script type="module" src="/tests/boards-fixture.tsx"></script></html>')
      })
    }}]})
  await server.listen()
  const url='http://127.0.0.1:'+server.httpServer.address().port+'/'
  browser=await chromium.launch({headless:true,executablePath:chromiumExecutable()})
  const page=await browser.newPage({viewport:{width:1160,height:780}})
  const errors=[],submitted=[],images=[]
  let lose=true
  page.setDefaultTimeout(10000)
  page.on('pageerror',e=>errors.push(e.message))
  await page.route('**/*',r=>r.request().url().startsWith(url)?r.continue():r.abort())
  await page.exposeFunction('boardCommand',async(cmd,args)=>{
    const result=await service.request(cmd,args)
    if(cmd==='preview_asset_image')images.push(args.versionId)
    if(cmd==='save_visual_board'){
      submitted.push(args.request)
      if(lose && !result.error){lose=false;return {error:'MIGRATION_COMMIT_UNKNOWN'}}
    }
    return result
  })
  await page.addInitScript(ids=>{
    window.boardFixture=ids
    window.__TAURI_INTERNALS__={invoke:async(cmd,args)=>{
      const result=await window.boardCommand(cmd,args)
      if(result.error)throw result.error
      return result.value
    }}
  },{projectId,workId,documentId})
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const clean=()=>page.locator('main[data-dirty=false]').waitFor()
  const dirty=()=>page.locator('main[data-dirty=true]').waitFor()
  const names=()=>page.locator('.bd-strip li button').evaluateAll(els=>els.map(el=>el.getAttribute('aria-label')))
  await page.goto(url+'board-test')
  await button('新建故事板').click();await dirty()
  await field('板名').fill('合成山行 · 分镜')
  await button('添加分镜').click();await field('卡片标题').fill('山脊远景')
  await field('镜头说明').fill('清晨的山路。')
  await field('作品节点').selectOption({label:'抵达山顶'})
  await field('图片版本').selectOption({label:'山色 · v1'})
  await page.locator('.bd-canvas-card img').evaluate(async img=>{await img.decode();if(img.naturalWidth!==48 || img.naturalHeight!==32)throw Error('Failed raster decode')})
  await button('添加分镜').click();await field('卡片标题').fill('鞋底近景')
  await button('添加连线').click();await field('连线标签').fill('反打')
  await button('前移卡片').click()
  assert.deepEqual(await names(),['序列卡片 · 鞋底近景','序列卡片 · 山脊远景'])
  await button('撤销故事板编辑').click()
  assert.deepEqual(await names(),['序列卡片 · 山脊远景','序列卡片 · 鞋底近景'])
  await button('重做故事板编辑').click()
  const card=button('画布卡片 · 山脊远景')
  const rect=await card.boundingBox()
  await page.mouse.move(rect.x+30,rect.y+30);await page.mouse.down()
  await page.mouse.move(rect.x+80,rect.y+70,{steps:5});await page.mouse.up()
  const moved=await card.boundingBox()
  assert.equal(moved.x-rect.x,50);assert.equal(moved.y-rect.y,40)
  await card.focus();await card.press('ArrowRight');assert.equal((await card.boundingBox()).x-moved.x,8)
  await button('放大画布').click()
  const canvas=field('画布平移'),box=await canvas.boundingBox()
  await page.mouse.move(box.x+box.width-30,box.y+30);await page.mouse.down()
  await page.mouse.move(box.x+box.width-70,box.y+80,{steps:4});await page.mouse.up()
  await button('关闭视觉故事板').click();await button('继续编辑').click()
  await button('保存故事板').click();await button('重试原提交').waitFor()
  assert.ok(await button('关闭视觉故事板').isDisabled())
  await button('重试原提交').click();await clean()
  assert.deepEqual(submitted[0],submitted[1]);assert.ok(new Set(images).size===1)
  const saved=submitted[0].board
  assert.deepEqual(saved.view,{x:-10,y:78,zoom:125})
  assert.equal(saved.cards[1].x,82)
  await button('关闭视觉故事板').click();await button('打开故事板').click()
  await card.waitFor();await button('序列卡片 · 山脊远景').click()
  assert.equal(await field('板名').inputValue(),'合成山行 · 分镜')
  assert.equal(await field('镜头说明').inputValue(),'清晨的山路。')
  assert.ok(await field('图片版本').inputValue());assert.equal(await page.locator('.bd-lines g').count(),1)
  assert.deepEqual(await names(),['序列卡片 · 鞋底近景','序列卡片 · 山脊远景'])
  if(process.env.VSS_EVIDENCE_IMAGE)await page.screenshot({path:process.env.VSS_EVIDENCE_IMAGE})
  await field('板名').dispatchEvent('compositionstart',{data:'测'})
  await dirty()
  await field('板名').dispatchEvent('compositionend',{data:''})
  await clean()
  await page.setViewportSize({width:390,height:710})
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=390))
  await field('板名').fill('本稿')
  const stale=structuredClone(submitted[0]);stale.commandId=crypto.randomUUID();stale.expectedRevision=1;stale.board.title='另一窗口'
  assert.ok((await service.request('save_visual_board',{request:stale})).value)
  await button('保存故事板').click();await button('保留本稿副本').click()
  await page.waitForFunction(()=>document.querySelector('.bd-inspector input')?.value==='本稿 · 副本')
  await button('保存故事板').click();await clean()
  assert.equal(new Set(submitted.at(-1).board.cards.map(c=>c.id).filter(id=>saved.cards.some(c=>c.id===id))).size,0)
  await field('板名').fill('待放弃');await button('关闭视觉故事板').click();await button('放弃并关闭').click()
  await button('打开故事板').click();await field('切换故事板').selectOption({label:'本稿 · 副本'})
  assert.equal(await field('板名').inputValue(),'本稿 · 副本')
  assert.deepEqual(errors,[])
  console.log('Passed storyboard editing, ordered immutable pins, visual links, camera, undo, D10 retry, conflict copy and SQLite reopen')
}finally{
  await browser?.close();await server?.close();await service.close()
}
