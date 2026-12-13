// UI-AT-04. Real React views and a Rust registry over a read-only synthetic
// SQLite project. Only the native WebView labels, transport and visibility
// events are supplied by the test. Windows placement is a separate smoke test.
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'
import { createServer } from 'vite'
import { chromium } from 'playwright'
import { chromiumExecutable, finishStudioCleanup, startService } from './studio-native.mjs'
import { desktopSchema } from './development-lineage.mjs'

const root = fileURLToPath(new URL('../',import.meta.url))
const test = 'workspace_windows::delivery_tests::chromium_group'
const service = startService(process.platform === 'win32' ? 'host::'+test : test, 900000)
let browser, server, failed=false, release
const activation = new Promise(resolve=>{release=resolve})
const calls = []
const errors = []
async function request(name,args={}) {
  calls.push(name)
  const result = await service.request(name,args)
  if (result.error) throw new Error(result.error)
  return result.value
}
try {
  const {labels,schema} = await service.started
  assert.equal(schema,desktopSchema)
  assert.equal(labels.length,2)
  server=await createServer({root,configFile:false,logLevel:'error',
    server:{host:'127.0.0.1',port:0,hmr:false,watch:null}})
  await server.listen()
  const url='http://127.0.0.1:'+server.httpServer.address().port+'/'
  browser=await chromium.launch({headless:true,executablePath:chromiumExecutable()})
  const context=await browser.newContext({viewport:{width:740,height:580}})
  const receipts=[]
  async function show(index,title,text) {
    const page=await context.newPage()
    let received
    const receipt=new Promise(resolve=>{received=resolve})
    page.on('pageerror',error=>errors.push(error.message))
    page.setDefaultTimeout(30000)
    await page.route('**/*',route=>route.request().url().startsWith(url)?route.continue():route.abort())
    await page.exposeFunction('nativeRequest',async (name,args)=>{
      const reply=await request(name,{...args,index})
      if(name==='workspace_slot_ready'){
        // Captured by the page at the instant the acknowledgement was sent.
        receipts.push({index,article:args.article})
        received()
        await activation
      }
      return reply
    })
    await page.addInitScript(label=>{
      window.__TAURI_INTERNALS__={
        metadata:{currentWindow:{label}},
        invoke:(name,args={})=>window.nativeRequest(name,name==='workspace_slot_ready'?
          {...args,article:document.querySelector('main article')?.textContent}:args),
      }
    },labels[index])
    await page.goto(url)
    await page.getByRole('heading',{name:title,exact:true}).waitFor()
    assert.equal(await page.locator('main article').textContent(), text)
    await page.getByText('正在等待窗口切换…',{exact:true}).waitFor()
    await page.waitForFunction(()=>document.querySelector('button[aria-label="刷新已保存内容"]')?.disabled)
    await Promise.race([receipt,new Promise((_,reject)=>{
      setTimeout(()=>reject(new Error('No acknowledgement from page '+index)),30000).unref()
    })])
    assert.equal(await page.getByRole('button',{name:'在主窗口定位'}).isDisabled(),true)
    return page
  }
  const one=await show(0,'独立对照','渡口的钟响了🌊')
  assert.deepEqual(await request('check_group'),{source:true,prepared:false,targets:3})
  const tooSoon=await service.request('publish_group',{})
  assert.ok(tooSoon.error)
  const two=await show(1,'章节定位','另一条时间线里的港湾')
  assert.deepEqual(receipts,[{index:0,article:'渡口的钟响了🌊'},{index:1,article:'另一条时间线里的港湾'}])
  assert.deepEqual(await request('check_group'),{source:true,prepared:true,targets:3})
  await request('publish_group')
  release()
  assert.deepEqual(await request('check_group'),{source:false,prepared:false,targets:2})
  for(const page of [one,two]){
    await page.waitForFunction(()=>document.querySelector('button[aria-label="刷新已保存内容"]')?.disabled===false)
    assert.equal(await page.getByRole('button',{name:'在主窗口定位'}).isEnabled(),true)
    await page.getByRole('button',{name:'刷新已保存内容'}).click()
    await page.waitForFunction(()=>document.querySelector('button[aria-label="刷新已保存内容"]')?.disabled===false)
    assert.equal(await page.getByRole('alert').count(),0)
  }
  assert.equal(calls.filter(name=>name==='workspace_read_slot').length,4)
  assert.equal(calls.filter(name=>name==='workspace_slot_ready').length,2)
  assert.deepEqual(errors,[])
  console.log('Passed UI-AT-04 saved revisions and DOM acknowledgements, premature publication rejected, two-view activation and refresh', {schema})
} catch(error) {
  failed=true
  throw error
} finally {
  release()
  await finishStudioCleanup([()=>browser?.close(),()=>server?.close(),()=>service.close()],failed)
}
