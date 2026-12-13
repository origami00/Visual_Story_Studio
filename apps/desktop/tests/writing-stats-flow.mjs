// Browser UI with controlled verified-operation responses. No app window, database or network.
import { strict as assert } from 'node:assert'
import { mkdir } from 'node:fs/promises'
import { resolve } from 'node:path'
import { chromium } from 'playwright'
import { build } from 'vite'

const output=process.argv[2] ? resolve(process.argv[2]) : null
if (output) await mkdir(output)
const fixture=String.raw`
  import React from 'react'
  import { createRoot } from 'react-dom/client'
  import { useWritingStats } from '/src/writingStats/useWritingStats'
  import { readWritingActivity } from '/src/writingStats/activity'
  import '/src/studio.css'
  const chapter=(id,title,text,archived=false)=>({id,title,text,archived,updatedAt:1})
  const work={id:'w',documentId:'doc',title:'渡口的风',revision:8,updatedAt:1,sectioned:true,
    chapters:[chapter('a','来信','天还没亮。\n\n渡轮靠岸时，她收到了第二封信。'),
      chapter('old','已归档','旧文'.repeat(4000),true),chapter('b','来信','潮汐'.repeat(7200)),
      chapter('c','退潮以后','远处传来一声汽笛。'.repeat(640))]}
  const host=createRoot(document.querySelector('#root'))
  const original=Storage.prototype.setItem
  Storage.prototype.setItem=function(k,v) {
    if (window.failStorage) throw new Error('full')
    original.call(this,k,v)
  }
  window.requests=[]
  window.__TAURI_INTERNALS__={async invoke(name,{request:q}) {
    if (name!=='writing_activity') throw Error('Unexpected command')
    window.requests.push(q)
    const row={commandId:'event',completedAt:q.dayStart+100,revision:q.expectedRevision,inserted:1834,
      removed:194,commandType:'chapter.save',source:'user',batchId:null}
    const answer={schema:1,query:q,dayComplete:true,sessionComplete:true,operations:[row]}
    if(window.mode==='error') throw Error('unavailable')
    if(window.mode==='partial') return {...answer,dayComplete:false}
    if(window.mode==='empty') return {...answer,operations:[]}
    if(window.mode==='old') return {...answer,query:{...q,expectedRevision:q.expectedRevision-1}}
    if(window.mode==='slow') return await new Promise(resolve=>{window.resume=()=>resolve(answer)})
    return answer
  }}
  function Test() {
    const [state,set]=React.useState({project:'p',work,chapter:'a',enabled:false,saving:'clean'})
    window.change=patch=>set(old=>({...old,...patch}))
    window.advance=()=>set(old=>({...old,work:{...old.work,revision:9}}))
    const writer={project:{id:state.project},work:state.work,chapter:state.work.chapters.find(c=>c.id===state.chapter),
      saving:{status:state.saving},busy:'',blockedExit:null,composing:React.useRef(false),fail:msg=>{window.failure=msg}}
    const panel=useWritingStats(writer,value=>{window.guarded=value},state.enabled?readWritingActivity:undefined)
    return <><button id="open" onClick={panel.open}>写作统计</button>{panel.dialog}</>
  }
  host.render(<React.StrictMode><Test/></React.StrictMode>)
`
const assets=await build({
  configFile:false,logLevel:'error',build:{write:false,minify:false,rolldownOptions:{input:'stats-test'}},
  plugins:[{name:'line-test', resolveId(id){if(id==='stats-test')return '\0stats-test.jsx'},
    load(id){if(id==='\0stats-test.jsx')return fixture}}],
})
const origin='http://127.0.0.1/'
const entry=assets.output.find(a=>a.isEntry).fileName
// Serve the exact in-memory production chunks, including deferred modules.
const resources=new Map(assets.output.map(asset=>[origin+asset.fileName,asset]))
const css=assets.output.filter(a=>a.fileName.endsWith('.css')).map(a=>a.source).join('\n')
const browser=await chromium.launch({...(process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH ?
  {executablePath:process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH} : {channel:'msedge'}),headless:true,timeout:90000})
const errors=[]
let page
try {
  page=await browser.newPage({viewport:{width:1100,height:800}})
  page.setDefaultTimeout(18000)
  page.on('pageerror',e=>{errors.push(e.message);console.error(e.message)})
  await page.route('**/*',route=>{
    if(route.request().url()==='http://127.0.0.1/stats') return route.fulfill({
      contentType:'text/html; charset=utf-8',
      body:'<!doctype html><html lang="zh-CN"><meta charset="utf-8"><body class="studio"><div id="root"></div></body></html>',
    })
    const asset=resources.get(route.request().url())
    if(asset?.type==='chunk') return route.fulfill({contentType:'text/javascript',body:asset.code})
    if(asset?.fileName.endsWith('.css')) return route.fulfill({contentType:'text/css',body:asset.source})
    errors.push('external request')
    return route.abort()
  })
  await page.goto('http://127.0.0.1/stats')
  await page.addStyleTag({content:css})
  await page.addScriptTag({type:'module',url:origin+entry})
  const modal=page.getByRole('dialog',{name:'写作统计'})
  const button=name=>modal.getByRole('button',{name,exact:true})
  const data=tag=>modal.getByTestId('stats-'+tag)
  const show=async()=>{await page.locator('#open').click();await modal.waitFor()}
  const close=async()=>{await button('关闭写作统计').click();await modal.waitFor({state:'detached'})}
  const set=async changes=>page.evaluate(next=>window.change(next),changes)
  const value=async tag=>(await data(tag).innerText()).replaceAll(',','')
  await show()
  assert.equal(await value('day-net'),'—')
  assert.equal(await value('session-added'),'—')
  assert.equal(await value('work-count'),String(20+14400+640*9))
  assert.equal(await page.evaluate(()=>window.requests.length),0)
  await button('设置目标').click()
  await modal.getByLabel('每日净增目标').fill('2000')
  await modal.getByLabel('全书目标').fill('80000')
  const due=await page.evaluate(()=>{
    const d=new Date()
    d.setDate(d.getDate()+80)
    return [d.getFullYear(),String(d.getMonth()+1).padStart(2,'0'),String(d.getDate()).padStart(2,'0')].join('-')
  })
  await modal.getByLabel('截止日期').fill(due)
  assert.equal(await page.evaluate(()=>window.guarded),true)
  // A native date input can handle Escape itself. Regardless of which layer
  // receives it, an unconfirmed Escape must never discard the edited form.
  await page.keyboard.press('Escape')
  await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
  await button('继续编辑').click()
  assert.equal(await modal.getByLabel('截止日期').inputValue(),due)
  assert.equal(await modal.getByLabel('全书目标').inputValue(),'80000')
  assert.equal(await modal.getByLabel('每日净增目标').inputValue(),'2000')
  // The date field has its own native picker. Exercise Escape in a text field
  // and the title-bar close button independently, without the picker's popup.
  await modal.getByLabel('每日净增目标').focus()
  await page.keyboard.press('Escape')
  await button('继续编辑').click()
  await button('关闭写作统计').click()
  await button('继续编辑').click()
  assert.equal(await page.evaluate(()=>window.guarded),true)
  await page.evaluate(()=>{window.failStorage=true})
  await button('保存目标').click()
  await modal.getByRole('alert').waitFor()
  assert.equal(await modal.getByLabel('每日净增目标').inputValue(),'2000')
  await page.evaluate(()=>{window.failStorage=false})
  await button('保存目标').click()
  await modal.getByText('目标已保存',{exact:true}).waitFor()
  await button('设置目标').waitFor()
  await page.waitForFunction(()=>!window.guarded)
  const stored=await page.evaluate(()=>Object.values(localStorage).map(v=>JSON.parse(v)))
  assert.deepEqual(stored,[{daily:2000,total:80000,due}])
  assert.equal(await page.evaluate(()=>window.guarded),false)
  await close()
  await page.evaluate(()=>{window.advance();window.change({enabled:true})})
  await show()
  await page.waitForFunction(()=>document.querySelector('[data-testid=stats-day-net]')?.textContent.includes('640'))
  assert.equal(await value('day-net'),'+1640')
  assert.equal(await value('session-added'),'1834')
  assert.equal(await page.evaluate(()=>window.requests.at(-1).sessionStartRevision),8)
  assert.equal(await data('daily-progress').getAttribute('value'),'82')
  if(output)await page.screenshot({path:resolve(output,'statistics.png')})
  await page.setViewportSize({width:550,height:660})
  await page.evaluate(()=>document.body.setAttribute('data-theme','light'))
  assert.ok(await modal.evaluate(el=>el.scrollWidth<=el.clientWidth))
  await button('设置目标').click()
  if(output)await page.screenshot({path:resolve(output,'goals-narrow.png')})
  await button('取消').click()
  await set({saving:'dirty'})
  await modal.getByText('含尚未保存的输入',{exact:true}).waitFor()
  await modal.locator('summary').click()
  const chapters = modal.getByRole('table',{name:'章节明细'})
  assert.equal(await chapters.getByRole('row').count(),4)
  assert.equal(await chapters.getByText(/来信/).count(),2)
  assert.equal(await chapters.getByText('已归档').count(),0)
  await modal.locator('summary').click()
  await set({saving:'clean'})
  await page.evaluate(()=>{window.mode='partial'})
  await button('刷新统计').click()
  await page.waitForFunction(()=>document.querySelector('[data-testid=stats-day-net]')?.textContent==='—')
  assert.equal(await value('session-added'),'1834')
  await page.evaluate(()=>{window.mode='empty'})
  await button('刷新统计').click()
  await page.waitForFunction(()=>document.querySelector('[data-testid=stats-day-net]')?.textContent==='0')
  await page.evaluate(()=>{window.mode='error'})
  await button('刷新统计').click()
  await modal.getByRole('alert').waitFor()
  assert.equal(await value('day-net'),'—')
  await page.evaluate(()=>{window.mode='old'})
  await button('刷新统计').click()
  await modal.getByRole('alert').waitFor()
  assert.equal(await value('day-net'),'—')
  await page.evaluate(()=>{window.mode='slow'})
  await button('刷新统计').click()
  await page.waitForFunction(()=>!!window.resume)
  await close()
  await page.evaluate(()=>{window.mode='empty';window.change({project:'different',chapter:'b'})})
  await show()
  await page.waitForFunction(()=>window.requests.at(-1).projectId==='different')
  await page.evaluate(()=>window.resume())
  await page.waitForFunction(()=>document.querySelector('[data-testid=stats-day-net]')?.textContent==='0')
  assert.equal(await value('chapter-count'),'14400')
  assert.equal(await page.evaluate(()=>window.requests.at(-1).sessionStartRevision),9)
  await button('设置目标').click()
  assert.equal(await modal.getByLabel('每日净增目标').inputValue(),'')
  assert.equal(await modal.getByLabel('全书目标').inputValue(),'')
  await button('取消').click()
  await close()
  assert.ok((await page.evaluate(()=>window.requests)).every(q=>Object.keys(q).sort().join(',')==='dayEnd,dayStart,documentId,expectedRevision,projectId,sessionStartRevision,workId'))
  assert.deepEqual(errors,[])
  console.log('Browser UI passed: stock, unknown/zero, session baseline, goal reload, close guard, failed preferences, privacy, date, stale results, late results, project switch, responsive layout')
} catch(error) {
  if(page && !page.isClosed()) {
    console.error(await page.locator('body').innerText({timeout:2000}).catch(()=>'unavailable'))
    if(output) await page.screenshot({path:resolve(output,'failure.png')}).catch(()=>{})
  }
  throw error
} finally {
  await browser.close()
}
