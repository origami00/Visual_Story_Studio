// Controlled window-manager replies exercise the React recovery UI without
// OS-level display changes. Physical DPI changes require a Windows session.
import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {fileURLToPath} from 'node:url'
import {createServer} from 'vite'
import {chromium} from 'playwright'
import {chromiumExecutable} from './studio-native.mjs'

const server=await createServer({
  root:fileURLToPath(new URL('../',import.meta.url)),configFile:false,logLevel:'error',
  plugins:[{
    name:'monitor-panel-fixture',
    resolveId(id){if(id==='/monitor-fixture.js')return id},
    load(id){if(id==='/monitor-fixture.js')return "export {createElement} from 'react';export {createRoot} from 'react-dom/client';export {WorkspacePanel} from '/src/workspaceWindows/WorkspacePanel.tsx';import '/src/studio.css'"},
  }],
  server:{host:'127.0.0.1',port:0,hmr:false,watch:null},
})
let browser
try{
  await server.listen()
  const root='http://127.0.0.1:'+server.httpServer.address().port+'/'
  browser=await chromium.launch({executablePath:chromiumExecutable(),headless:true})
  const context=await browser.newContext({viewport:{width:820,height:620}})
  const errors=[]
  const projectId=randomUUID()
  const target={workId:randomUUID(),documentId:randomUUID(),chapterId:randomUUID()}
  const key='vss.writer.workspaces.v1.'+projectId
  const saved=JSON.stringify({version:2,slots:[{role:'reference',target}]})
  const boot=async(page,initial)=>{
    page.setDefaultTimeout(15000)
    page.on('pageerror',e=>errors.push(e.message))
    await page.route('**/*',route=>{
      const url=route.request().url()
      if(url===root+'recovery')return route.fulfill({contentType:'text/html; charset=utf-8',
        body:'<!doctype html><html lang="zh-CN"><body class="studio"><textarea>未保存的草稿</textarea><div id="root"></div></body></html>'})
      return url.startsWith(root)?route.continue():route.abort()
    })
    await page.goto(root+'recovery')
    await page.evaluate(async({projectId,target,key,saved,initial})=>{
      if(initial)localStorage.setItem(key,saved)
      const {createElement,createRoot,WorkspacePanel}=await import('/monitor-fixture.js')
      window.results=[]
      window.mode=initial?'broken':'visible'
      window.__TAURI_INTERNALS__={invoke:async(name,args)=>{
        if(args.projectId!==projectId)throw Error('wrong project')
        window.results.push(name)
        if(name==='workspace_reveal_slots'){
          if(window.mode==='broken')throw '屏幕位置不可用。'
          if(window.mode==='wait')await new Promise(resolve=>{window.resume=resolve})
          return
        }
        if(name!=='workspace_list_slots')throw Error('unexpected IPC')
        if(window.mode==='broken'||window.mode==='failedRead')throw '无法确认所有辅助窗口的位置。'
        return [{role:'navigator',target,placement:{preferOther:false,width:620,height:400,x:50,y:50}}]
      }}
      const writer={busy:'',error:'',project:{works:[{id:target.workId,documentId:target.documentId,
        chapters:[{id:target.chapterId}]}]}}
      createRoot(document.querySelector('#root')).render(createElement(WorkspacePanel,{
        projectId,target,light:false,writer,onClose(){window.closedPanel=true},
      }))
    },{projectId,target,key,saved,initial})
  }
  const page=await context.newPage()
  await boot(page,true)
  const old=()=>page.evaluate(k=>localStorage.getItem(k),key)
  const button=name=>page.getByRole('button',{name,exact:true})
  const text=label=>page.getByText(label,{exact:true}).waitFor()
  const mode=m=>page.evaluate(mode=>{window.mode=mode},m)
  const reveal=button('将窗口移回屏幕')
  const save=button('记住当前布局')
  await text('无法确认所有辅助窗口的位置。')
  assert.ok(await reveal.isEnabled())
  assert.ok(await save.isDisabled())
  await reveal.click()
  await text('屏幕位置不可用。')
  await mode('failedRead')
  await reveal.click()
  await text('无法确认所有辅助窗口的位置。')
  assert.equal(await page.getByText('辅助窗口已移回可见屏幕。').count(),0)
  assert.equal(await old(),saved)
  await mode('wait')
  await reveal.click()
  await page.waitForFunction(()=>!!window.resume)
  assert.ok(await reveal.isDisabled())
  assert.ok(await save.isDisabled())
  await page.evaluate(()=>{window.mode='visible';window.resume()})
  await text('辅助窗口已移回可见屏幕。')
  await text('当前打开 1 个窗口')
  assert.equal(await old(),saved)
  await mode('broken')
  await save.click()
  await text('无法确认所有辅助窗口的位置。')
  assert.equal(await old(),saved)
  await mode('visible')
  await button('刷新').click()
  await text('当前打开 1 个窗口')
  const peer=await context.newPage()
  await boot(peer,false)
  await peer.getByText('当前打开 1 个窗口',{exact:true}).waitFor()
  const peerButton=name=>peer.getByRole('button',{name,exact:true})
  await save.click()
  await text('辅助窗口布局已保存。')
  const v3=await old()
  assert.equal(JSON.parse(v3).revision,1)
  await peerButton('记住当前布局').click()
  await peer.getByText('另一窗口已修改辅助窗口布局。请刷新后核对再试。',{exact:true}).waitFor()
  assert.equal(await old(),v3)
  await peerButton('刷新').click()
  await peer.getByText('当前打开 1 个窗口',{exact:true}).waitFor()
  await peerButton('记住当前布局').click()
  await peer.getByText('辅助窗口布局已保存。',{exact:true}).waitFor()
  assert.equal(JSON.parse(await old()).revision,2)
  await peer.close()
  assert.equal(JSON.parse(await old()).slots[0].role,'navigator')
  assert.equal(await page.locator('textarea').inputValue(),'未保存的草稿')
  assert.deepEqual(errors,[])
  console.log('Passed Chromium workspace recovery panel with controlled monitor failures, readback and two-page conflicts')
}finally{
  await browser?.close()
  await server.close()
}
