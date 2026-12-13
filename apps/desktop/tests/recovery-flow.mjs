// Linux Chromium / synthetic IPC only. No Windows, native process kill or SQLite claim.
import assert from 'node:assert/strict'
import { chromium } from 'playwright'
import { createServer } from 'vite'
const server=await createServer({root:process.cwd(),server:{host:'127.0.0.1',port:0}});await server.listen()
const browser=await chromium.launch({executablePath:process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH||'/usr/bin/chromium',headless:true})
const page=await browser.newPage({viewport:{width:1150,height:820}});const errors=[];page.on('pageerror',e=>errors.push(e.message))
try{
 const address=server.httpServer.address();await page.goto(`http://127.0.0.1:${address.port}/tests/recovery-fixture.html`)
 const field=page.locator('textarea[data-sp-key="line"]');await field.waitFor();await field.fill('恢复草稿\n含新段')
 await page.waitForFunction(()=>window.recoveryFixture.state().buffers.length===1)
 let state=await page.evaluate(()=>window.recoveryFixture.state());assert.equal(state.saved.revision,1);assert.equal(state.saved.lines[0].text,'磁盘原稿\r\n尾')
 await page.evaluate(()=>window.recoveryFixture.crash());await page.getByRole('dialog',{name:'发现未提交的恢复草稿'}).waitFor();await page.getByRole('button',{name:'追加恢复',exact:true}).click();await field.waitFor();assert.equal(await field.inputValue(),'恢复草稿\n含新段')
 state=await page.evaluate(()=>window.recoveryFixture.state());assert.equal(state.saved.revision,2);assert.equal(state.buffers.length,0)
 await page.getByRole('button',{name:'剧本历史',exact:true}).click();await page.getByRole('button',{name:'第 1 次记录 · 初稿',exact:true}).click();await page.getByRole('button',{name:'追加恢复此剧本',exact:true}).click();await page.getByRole('button',{name:'重试未确认恢复',exact:true}).waitFor()
 await page.evaluate(()=>window.recoveryFixture.close());assert.equal(await page.getByRole('dialog',{name:'剧本历史'}).count(),1)
 await page.getByRole('button',{name:'重试未确认恢复',exact:true}).click();await page.getByText('已返回项目库',{exact:true}).waitFor();state=await page.evaluate(()=>window.recoveryFixture.state());assert.equal(state.restores.length,2);assert.deepEqual(state.restores[0],state.restores[1]);assert.equal(state.saved.revision,3);assert.equal(state.saved.lines[0].text,'磁盘原稿\r\n尾')
 await page.evaluate(()=>window.recoveryFixture.reopen());await field.waitFor();await field.fill('明确放弃的新输入');await page.waitForFunction(()=>window.recoveryFixture.state().buffers.length===1)
 await page.evaluate(()=>window.recoveryFixture.close());await page.getByRole('button',{name:'放弃本次改动',exact:true}).click();await page.getByRole('button',{name:'确认放弃并关闭',exact:true}).click();await page.getByText('已返回项目库',{exact:true}).waitFor()
 state=await page.evaluate(()=>window.recoveryFixture.state());assert.equal(state.buffers.length,0);assert.equal(state.saved.lines[0].text,'磁盘原稿\r\n尾');assert.deepEqual(errors,[])
 console.log('PASS creative recovery renderer: staged restart, explicit recovery, history acknowledgement loss, queued native close and draft disposal')
}catch(error){console.error('Renderer errors',errors);console.error((await page.locator('body').innerText()).slice(0,1200));throw error}finally{await browser.close();await server.close()}
