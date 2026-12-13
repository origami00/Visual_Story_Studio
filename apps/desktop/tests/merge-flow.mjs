// Linux Chromium / synthetic IPC. Native SQLite/history integrity are separate Rust tests.
import assert from 'node:assert/strict'
import { chromium } from 'playwright'
import { createServer } from 'vite'
const server=await createServer({root:process.cwd(),server:{host:'127.0.0.1',port:0}});await server.listen()
const browser=await chromium.launch({executablePath:process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH||'/usr/bin/chromium',headless:true})
const page=await browser.newPage({viewport:{width:1150,height:820}});const errors=[];page.on('pageerror',e=>errors.push(e.message))
try{
 const address=server.httpServer.address();await page.goto(`http://127.0.0.1:${address.port}/tests/merge-fixture.html`)
 await page.getByRole('button',{name:'生成三方合并计划',exact:true}).click()
 const preview=page.getByRole('button',{name:'预览完整合并结果',exact:true});assert.equal(await preview.isDisabled(),true)
 await page.getByLabel('我已确认所选共同基线与派生关系',{exact:true}).check();assert.equal(await preview.isDisabled(),true)
 await page.getByRole('button',{name:'采用输入版本',exact:true}).click();await preview.click();await page.getByRole('heading',{name:'保存前预览',exact:true}).waitFor()
 const result=page.getByLabel('完整合并结果',{exact:true});const first=await result.textContent();assert.equal(first.endsWith('\r'),false);assert.equal(/[\ud800-\udbff]$/.test(first),false)
 await page.locator('.merge-review').getByRole('button',{name:'下一页',exact:true}).click();assert.notEqual(await result.textContent(),first)
 await page.getByRole('button',{name:'自定此段',exact:true}).click();assert.equal(await page.getByRole('heading',{name:'保存前预览',exact:true}).count(),0)
 const custom=page.getByLabel('自定冲突 conflict-1',{exact:true});await custom.fill('共同🙂\n尾')
 await preview.click();assert.equal(await page.getByRole('button',{name:'追加保存合并结果',exact:true}).isDisabled(),true)
 await page.getByLabel('我已核对预览结果，保存为新历史',{exact:true}).check();await page.getByRole('button',{name:'追加保存合并结果',exact:true}).click();await page.getByRole('button',{name:'重试未确认保存',exact:true}).waitFor()
 assert.equal(await page.getByRole('button',{name:'采用共同基线',exact:true}).isDisabled(),true);assert.equal(await custom.isEditable(),false)
 await page.getByRole('button',{name:'重试未确认保存',exact:true}).click();await page.getByText('已重读现稿并返回文稿',{exact:true}).waitFor()
 let state=await page.evaluate(()=>window.mergeFixture.state());assert.equal(state.commits.length,2);assert.deepEqual(state.commits[0],state.commits[1]);assert.equal(state.saved.variant.revision,3);assert.equal(state.saved.variant.text.endsWith('共同🙂\n尾'),true)
 await page.evaluate(()=>window.mergeFixture.reopen());await page.getByRole('button',{name:'生成三方合并计划',exact:true}).click();await page.getByRole('button',{name:'自定此段',exact:true}).click()
 await custom.dispatchEvent('compositionstart');await page.evaluate(()=>window.mergeFixture.close());assert.equal(await page.getByRole('dialog',{name:'退出本次合并',exact:true}).count(),0)
 await custom.dispatchEvent('compositionend');await page.getByRole('dialog',{name:'退出本次合并',exact:true}).waitFor();await page.getByRole('button',{name:'确认退出并重读现稿',exact:true}).click();await page.getByText('已重读现稿并返回文稿',{exact:true}).waitFor()
 state=await page.evaluate(()=>window.mergeFixture.state());assert.equal(state.saved.variant.revision,3);assert.equal(state.commits.length,2);assert.deepEqual(errors,[])
 console.log('PASS merge renderer: lineage, per-conflict choice, full preview, UTF-16 pagination, invalidation, lost acknowledgement replay, IME close and authoritative reread')
}catch(error){console.error('Renderer errors',errors);console.error((await page.locator('body').innerText()).slice(0,1800));throw error}finally{await browser.close();await server.close()}
