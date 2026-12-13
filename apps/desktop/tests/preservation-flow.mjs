// Linux Chromium synthetic IPC. SQLite and Windows NTFS tests are separate.
import assert from'node:assert/strict'
import{chromium}from'playwright'
import{createServer}from'vite'
const server=await createServer({root:process.cwd(),server:{host:'127.0.0.1',port:0}});await server.listen()
const browser=await chromium.launch({executablePath:process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH||'/usr/bin/chromium',headless:true})
const page=await browser.newPage({viewport:{width:1150,height:820}}),errors=[];page.on('pageerror',e=>errors.push(e.message))
try{
 const address=server.httpServer.address();await page.goto('http://127.0.0.1:'+address.port+'/tests/preservation-fixture.html')
 const source=page.getByLabel('保全记录',{exact:true});await source.selectOption('backup');assert.equal(await source.locator('option[value=legacy]').isDisabled(),true)
 await page.getByRole('button',{name:'选择恢复出的独立副本并核验',exact:true}).click();await page.getByText('Synthetic/RestoredCopy',{exact:true}).waitFor()
 await page.getByRole('button',{name:'核验小说 · 小说正文',exact:true}).click();await page.getByRole('button',{name:'第一章',exact:true}).click()
 const text=page.getByLabel('核验文本',{exact:true});await text.waitFor();const first=await text.textContent();assert.equal(/[\ud800-\udbff]$/.test(first),false)
 const exported=page.getByRole('button',{name:'另存整段核验文本',exact:true});assert.equal(await exported.isDisabled(),true)
 await page.getByRole('button',{name:'下一页',exact:true}).click();assert.equal((first+await text.textContent()).endsWith('🙂\r\n保全原文\r尾'),true)
 const ack=page.getByLabel('已核对来源与选中段落，另存此段完整文本',{exact:true});await ack.check();await exported.click();await page.getByText('已另存核验文本：Synthetic/IndependentExport.txt',{exact:true}).waitFor()
 let state=await page.evaluate(()=>window.preservationFixture.state());assert.equal(state.outputs[0].text,state.current);const envelope=state.calls.find(c=>c.command==='recovery_copy_export').args;assert.equal('text'in envelope,false);assert.equal('path'in envelope,false);assert.equal(envelope.source.copyToken,'native-readonly-token')
 await page.getByLabel('检查记录',{exact:true}).selectOption('history');await page.getByRole('button',{name:'第一章',exact:true}).click();await page.waitForFunction(()=>document.querySelector('[aria-label="核验文本"]')?.textContent==='旧版🙂\r\n核验历史');assert.equal(await exported.isDisabled(),true)
 await page.evaluate(()=>window.preservationFixture.stale());await ack.check();await exported.click();await page.getByRole('alert').waitFor();assert.match(await page.getByRole('alert').innerText(),/已变化/)
 await page.evaluate(()=>window.preservationFixture.hold());await page.getByRole('button',{name:'第一章',exact:true}).click();await page.evaluate(()=>window.preservationFixture.close());assert.equal(await page.getByText('已返回项目库，原登记未变',{exact:true}).count(),0);await page.evaluate(()=>window.preservationFixture.release());await page.getByText('已返回项目库，原登记未变',{exact:true}).waitFor()
 state=await page.evaluate(()=>window.preservationFixture.state());assert.equal(state.outputs.length,1);assert.equal(state.calls.some(c=>c.command==='backup_release'),true);assert.equal(state.calls.some(c=>/open_project|activate|save_text/.test(c.command)),false);assert.deepEqual(errors,[])
 console.log('PASS preservation renderer: independent copy, exact pages, immutable history, native export, stale refusal and queued close')
}catch(error){console.error(errors);console.error((await page.locator('body').innerText()).slice(0,1800));throw error}finally{await browser.close();await server.close()}
