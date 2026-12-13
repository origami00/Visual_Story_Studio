// Real editor and separate Chromium pages backed by the portable slot
// registry. The driver supplies Tauri labels, transport and creation failures.
import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

const test='workspace_windows::transfer_tests::chromium_reader'
await runStudio(async({page,open,commands,request})=>{
  await page.setViewportSize({width:1640,height:960})
  const main=page.getByRole('textbox',{name:'正文',exact:true})
  const preview=page.locator('[data-kind=preview]')
  const button=(panel,name)=>panel.getByRole('button',{name,exact:true})
  const transfer=button(preview,'移到独立窗口')
  const errors=[],children=[],reservations=[]
  const text=Array.from({length:150},(_,i)=>'第'+(i+1)+'段　🌊合成港湾的灯塔，水声与绳结。').join('\n')
  let fail=true
  await page.exposeFunction('showSlot',async (slot,args)=>{
    reservations.push(args.request)
    if(fail){
      fail=false
      assert.deepEqual((await request('abort_open_fixture',{})).value,0)
      return false
    }
    const child=await page.context().browser().newPage({viewport:{width:760,height:640}})
    child.setDefaultTimeout(30000)
    child.on('pageerror',error=>errors.push(error.message))
    await child.exposeFunction('slotRequest',async (cmd,args)=>{
      const reply=await request(cmd,{...args,slot})
      if(reply.error){console.error('slot rejected',cmd,reply.error);throw new Error(reply.error)}
      return reply.value
    })
    await child.addInitScript(label=>{
      window.__TAURI_INTERNALS__={metadata:{currentWindow:{label}},invoke:(cmd,args={})=>window.slotRequest(cmd,args)}
    },slot)
    try {
      await child.goto(page.url())
      await child.waitForFunction(()=>document.querySelector('button[aria-label="刷新已保存内容"]')?.disabled===false ||
        !!document.querySelector('[role="alert"]'))
      assert.equal(await child.locator('main article').textContent(),text)
      assert.equal(await child.getByRole('alert').count(),0)
      assert.equal(await preview.count(),1,'source still mounted until native publication')
      children.push(child)
      return true
    }catch(e){
      console.error('child failure',String(e),errors,await child.locator('footer').innerText({timeout:1000}).catch(()=>'(no footer)'))
      errors.push(String(e))
      await request('abort_open_fixture',{})
      return false
    }
  })
  await page.evaluate(()=>{
    const invoke=window.__TAURI_INTERNALS__.invoke
    window.advances=[]
    window.__TAURI_INTERNALS__.invoke=async(cmd,args)=>{
      if(cmd!=='workspace_open_slots')return invoke(cmd,args)
      const label=await invoke(cmd,args)
      const result=await window.showSlot(label,args)
      window.advances.push(result)
      if(!result)throw '未能创建独立窗口，原面板已保留。'
    }
  })
  await main.fill(text)
  const manuscript=await main.elementHandle()
  await page.locator('[data-kind=script] .desk-label').click()
  await page.getByRole('menuitem',{name:'左右拆分',exact:true}).click()
  await transfer.waitFor()
  const reader=preview.locator('.reader-scroll')
  const source=await reader.elementHandle()
  await reader.evaluate(el=>{
    const p=el.querySelectorAll('p')[59]
    el.scrollTop+=p.getBoundingClientRect().top-el.getBoundingClientRect().top-el.clientTop+3
  })
  const position=await reader.evaluate(el=>el.scrollTop)
  assert.ok(position>100)
  await transfer.click()
  await page.waitForFunction(()=>window.advances.length===1)
  await page.waitForFunction(()=>document.querySelector('.reader-pane')?.inert===false)
  assert.equal(await reader.evaluate((el,old)=>old===el,source),true)
  assert.ok(Math.abs(await reader.evaluate(el=>el.scrollTop)-position)<3)
  assert.equal(await main.inputValue(),text)
  assert.equal(reservations[0].resume.paragraph,59)
  assert.equal(JSON.stringify(reservations[0]).includes('灯塔'),false)
  const tampered=structuredClone(reservations[0])
  tampered.resume.textSha256='0'.repeat(64)
  assert.match((await request('workspace_open_slots',{request:tampered})).error,/对照章节/)
  await button(preview,'另开此章').click()
  await page.waitForFunction(()=>window.advances.length===2)
  assert.deepEqual(errors,[])
  assert.equal(children.length,1)
  assert.equal(await reader.evaluate((el,old)=>old===el,source),true)
  await transfer.click()
  await preview.waitFor({state:'detached'})
  assert.equal(children.length,2)
  for(const child of children){
    const offset=await child.locator('main').evaluate(el=>{
      const node=el.querySelector('article').firstChild
      const range=document.createRange()
      const start=node.textContent.indexOf('第60段')
      range.setStart(node,start)
      range.setEnd(node,start+2)
      return range.getBoundingClientRect().top-el.getBoundingClientRect().top
    })
    assert.ok(Math.abs(offset)<15,'new window must show original paragraph, offset '+offset)
    await child.close()
  }
  assert.equal(await main.evaluate((el,old)=>old===el,manuscript),true)
  assert.equal(await main.inputValue(),text)
  assert.deepEqual(errors,[])
  assert.equal(commands.filter(c=>c==='save_document').length,1)
  await open()
  assert.equal(await main.inputValue(),text)
  console.log('Passed independent chapter transfer, stale source, rollback, copy, move and reopen')
},{testName:process.platform==='win32'?'host::'+test:test,timeoutMs:45000,startupTimeoutMs:900000})

